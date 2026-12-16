// SPDX-License-Identifier: Apache-2.0
use super::{CopyStage, Identity, ReuseMethod, Slot, destination_key, disk_full, platform};
use crate::payload_sink_error;
use regen_core::site_accounting::copy_count;
use regen_core::{
    Cancellation, CopyBinding, OutputSink, SinkError, StreamHandle, StreamHasher,
    contracts::{Diagnostic, OutputDeclaration, OutputDeclarationKind},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::{self, Write},
    path::PathBuf,
};

pub(super) const PARTIAL_SUFFIX: &str = ".partial";

type Paths<'a> = BTreeMap<&'a str, (&'a str, &'a str)>;
type Result<T, E = SinkError> = std::result::Result<T, E>;

struct Output<'a> {
    file: File,
    resource: &'a str,
    destination: &'a str,
    maximum: u64,
    length: u64,
    hash: StreamHasher,
}

pub(super) struct CopyOutputSink<'a, 'root> {
    stage: &'a mut CopyStage<'root>,
    paths: &'a Paths<'a>,
    cancel: &'a dyn Cancellation,
    started: BTreeSet<&'a str>,
    pending: BTreeMap<u32, Output<'a>>,
    base_bindings: usize,
    base_metadata_bytes: u64,
    metadata: u64,
    bytes: u64,
    failed: bool,
}

impl<'a, 'root> CopyOutputSink<'a, 'root> {
    pub(super) fn new(
        stage: &'a mut CopyStage<'root>,
        paths: &'a Paths<'a>,
        cancel: &'a dyn Cancellation,
    ) -> Self {
        Self {
            base_bindings: stage.bindings.len(),
            base_metadata_bytes: stage.metadata_bytes,
            metadata: stage.metadata_bytes,
            stage,
            paths,
            cancel,
            started: BTreeSet::new(),
            pending: BTreeMap::new(),
            bytes: 0,
            failed: false,
        }
    }

    fn partial(&self, handle: u32) -> PathBuf {
        self.stage
            .directory
            .join(format!("{handle}{PARTIAL_SUFFIX}"))
    }

    fn rollback(&mut self) {
        self.failed = true;
        self.stage.failed = true;
        self.stage.available = None;
        for (handle, output) in std::mem::take(&mut self.pending) {
            drop(output);
            let _ = fs::remove_file(self.partial(handle));
        }
        for index in self.base_bindings..self.stage.bindings.len() {
            let _ = fs::remove_file(self.stage.slot(index));
        }
        self.stage.bindings.truncate(self.base_bindings);
        self.stage.slots.truncate(self.base_bindings);
        self.stage.metadata_bytes = self.base_metadata_bytes;
    }

    fn attempt<T>(&mut self, f: impl FnOnce(&mut Self) -> Result<T>) -> Result<T> {
        if self.failed || self.stage.failed {
            return Err(SinkError::InvalidState);
        }
        let result = if self.cancel.is_cancelled() {
            Err(SinkError::Cancelled)
        } else {
            f(self)
        };
        result.inspect_err(|_| self.rollback())
    }
}

impl Drop for CopyOutputSink<'_, '_> {
    fn drop(&mut self) {
        if !self.pending.is_empty() {
            self.rollback();
        }
    }
}

impl OutputSink for CopyOutputSink<'_, '_> {
    fn begin(&mut self, declaration: &OutputDeclaration<'_>) -> Result<StreamHandle> {
        self.attempt(|this| {
            let (&id, &(resource, destination)) = this
                .paths
                .get_key_value(declaration.id.0)
                .filter(|_| declaration.kind != OutputDeclarationKind::Report)
                .ok_or(SinkError::UndeclaredOutput)?;
            if this.started.contains(id) {
                return Err(SinkError::DuplicateId);
            }
            if !regen_core::portable_path(resource) || destination_key(destination).is_err() {
                return Err(SinkError::UndeclaredOutput);
            }
            let limits = this.stage.remaining_limits();
            if (this.stage.copy_count() + this.pending.len()) as u64 >= copy_count(&limits)
                || this.started.len() as u64 >= limits.streams
                || this.pending.len() as u64 >= limits.open_streams
            {
                return Err(SinkError::LimitExceeded);
            }
            this.stage
                .charge_metadata(&mut this.metadata, resource, destination)
                .map_err(|error| payload_sink_error(&error))?;
            let Ok(handle) = u32::try_from(this.started.len()) else {
                return Err(SinkError::LimitExceeded);
            };
            let file =
                File::create_new(this.partial(handle)).map_err(|e| io_rejection(e.kind()))?;
            this.started.insert(id);
            this.pending.insert(
                handle,
                Output {
                    file,
                    resource,
                    destination,
                    maximum: limits.stream_bytes.min(declaration.maximum_bytes),
                    length: 0,
                    hash: StreamHasher::new(),
                },
            );
            Ok(StreamHandle(handle))
        })
    }

    fn write(&mut self, stream: StreamHandle, bytes: &[u8]) -> Result<()> {
        self.attempt(|this| {
            let output = this
                .pending
                .get_mut(&stream.0)
                .ok_or(SinkError::InvalidState)?;
            let count = bytes.len() as u64;
            let total = this
                .bytes
                .checked_add(count)
                .ok_or(SinkError::LimitExceeded)?;
            let length = output
                .length
                .checked_add(count)
                .ok_or(SinkError::LimitExceeded)?;
            if length > output.maximum
                || total
                    > this
                        .stage
                        .limits
                        .output_bytes
                        .min(this.stage.limits.spool_bytes)
            {
                return Err(SinkError::LimitExceeded);
            }
            let available = this
                .stage
                .available
                .filter(|n| *n >= count)
                .or_else(|| platform::available(&this.stage.directory).ok());
            if available.is_some_and(|n| n < count) {
                return Err(SinkError::LimitExceeded);
            }
            output
                .file
                .write_all(bytes)
                .map_err(|e| io_rejection(e.kind()))?;
            output.hash.update(bytes);
            output.length = length;
            this.bytes = total;
            this.stage.available = available.map(|n| n - count);
            Ok(())
        })
    }

    fn end(&mut self, stream: StreamHandle) -> Result<()> {
        self.attempt(|this| {
            let partial = this.partial(stream.0);
            let target = this.stage.slot(this.stage.bindings.len());
            let output = this
                .pending
                .get_mut(&stream.0)
                .ok_or(SinkError::InvalidState)?;
            let binding = CopyBinding::new(
                output.destination.into(),
                output.length,
                std::mem::take(&mut output.hash).finish(),
                output.resource.into(),
            )
            .map_err(|error| payload_sink_error(&error))?;
            let mut metadata = this.stage.metadata_bytes;
            this.stage
                .charge_metadata(&mut metadata, output.resource, output.destination)
                .map_err(|error| payload_sink_error(&error))?;
            output.file.sync_all().map_err(|e| io_rejection(e.kind()))?;
            fs::rename(partial, &target).map_err(|e| io_rejection(e.kind()))?;
            let Ok(identity) = Identity::read(&output.file) else {
                this.pending.remove(&stream.0);
                this.stage.available = None;
                let _ = fs::remove_file(target);
                return Err(SinkError::IoUncertain);
            };
            this.pending.remove(&stream.0);
            this.stage.bindings.push(binding);
            this.stage.slots.push(Slot {
                identity,
                installed: None,
                method: Some(ReuseMethod::Streamed),
                control: false,
                unchanged: false,
            });
            this.stage.metadata_bytes = metadata;
            Ok(())
        })
    }

    fn diagnostic(&mut self, _: &Diagnostic<'_>) -> Result<()> {
        // The executable transport retains validated diagnostics, not the copy stage.
        self.attempt(|_| Ok(()))
    }
}

fn io_rejection(kind: io::ErrorKind) -> SinkError {
    if disk_full(kind) {
        SinkError::LimitExceeded
    } else {
        SinkError::IoUncertain
    }
}
