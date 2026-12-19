// SPDX-License-Identifier: Apache-2.0
#[cfg(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
use super::linux;
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
use super::macos as linux;
#[cfg(all(target_os = "windows", target_arch = "x86_64"))]
use super::windows as linux;
#[cfg(windows)]
use super::windows::AsRawFd;
use super::{
    ExecutableProvider, FrameRejection, FrameRejectionCheck, FrameRejectionStage, LOAD_LIMITATION,
    ProcessObservation, TransportObservation,
};
use crate::control::{self, Schemas, number, protocol, text};
use regen_core::{
    ArtifactStorage, CommonContract, Error, InvocationContext, OutputSink, Result, StreamHandle,
    StreamHasher,
    contracts::{ArtifactRef, Disposition, Limits, Operation, ResourceKind},
};
use serde_json::{Value, json};
#[cfg(target_os = "macos")]
use std::os::fd::AsRawFd;
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    io::{self, Read, Write},
    process::Child,
    time::{Duration, Instant},
};

fn provider(message: impl Into<String>) -> Error {
    Error::new(Disposition::ProviderError, "provider_error", message)
}
fn sink_error(e: regen_core::SinkError) -> Error {
    match e {
        regen_core::SinkError::LimitExceeded => Error::limit("output sink"),
        regen_core::SinkError::Cancelled => {
            Error::new(Disposition::Cancelled, "cancelled", "sink cancelled")
        }
        _ => protocol(format!("sink rejected output: {e:?}")),
    }
}
fn disposition(s: &str) -> Result<Disposition> {
    Ok(match s {
        "completed" => Disposition::Completed,
        "unsupported" => Disposition::Unsupported,
        "invalid_input" => Disposition::InvalidInput,
        "dependency_incomplete" => Disposition::DependencyIncomplete,
        "limit_exceeded" => Disposition::LimitExceeded,
        "cancelled" => Disposition::Cancelled,
        "timeout" => Disposition::Timeout,
        "protocol_error" => Disposition::ProtocolError,
        "provider_error" => Disposition::ProviderError,
        _ => return Err(protocol("unknown disposition")),
    })
}
struct Frame {
    prefix: [u8; 13],
    metadata: Vec<u8>,
    payload: Vec<u8>,
    position: usize,
    submitted: bool,
    end: Option<usize>,
}
impl Frame {
    fn control(kind: u8, value: &impl serde::Serialize, limits: &Limits) -> Result<Self> {
        let metadata =
            crate::bounded_json(value, limits.control_bytes.min(limits.memory_bytes / 128))?;
        Self::new(kind, metadata, Vec::new(), None)
    }
    fn new(kind: u8, metadata: Vec<u8>, payload: Vec<u8>, end: Option<usize>) -> Result<Self> {
        let mut prefix = [0u8; 13];
        prefix[0] = kind;
        prefix[1..5].copy_from_slice(
            &u32::try_from(metadata.len())
                .map_err(|_| Error::limit("metadata prefix"))?
                .to_be_bytes(),
        );
        prefix[5..13].copy_from_slice(&(payload.len() as u64).to_be_bytes());
        Ok(Self {
            prefix,
            metadata,
            payload,
            position: 0,
            submitted: false,
            end,
        })
    }
    fn len(&self) -> usize {
        13 + self.metadata.len() + self.payload.len()
    }
    fn write(&mut self, out: &mut impl Write) -> io::Result<bool> {
        // A nonblocking worker can own these bytes before acknowledging any.
        // Pin this frame even when its first write returns WouldBlock.
        self.submitted = true;
        let at = self.position;
        let bytes = if at < 13 {
            &self.prefix[at..]
        } else if at < 13 + self.metadata.len() {
            &self.metadata[at - 13..]
        } else {
            &self.payload[at - 13 - self.metadata.len()..]
        };
        match out.write(bytes) {
            Ok(0) => Err(io::Error::new(
                io::ErrorKind::BrokenPipe,
                "provider closed stdin",
            )),
            Ok(n) => {
                self.position += n;
                Ok(self.position == self.len())
            }
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                ) =>
            {
                Ok(false)
            }
            Err(e) => Err(e),
        }
    }
}
fn queue_frame(queue: &mut VecDeque<Frame>, frame: Frame, priority: bool) {
    if priority && queue.front().is_some_and(|f| f.submitted) {
        queue.insert(1, frame);
    } else if priority {
        queue.push_front(frame);
    } else {
        queue.push_back(frame);
    }
}
struct Input<'a> {
    artifact: &'a ArtifactRef<'a>,
    direction: &'static str,
    id: u64,
    offset: u64,
    credit: u64,
    begun: bool,
    ending: bool,
    ended: bool,
    hash: Option<StreamHasher>,
}
struct Output {
    declaration: usize,
    handle: StreamHandle,
    offset: u64,
    credit: u64,
    digest: Option<StreamHasher>,
    sha256: Option<String>,
    report: bool,
    report_content: Vec<u8>,
    ended: bool,
}
struct Session<'a, 'b> {
    context: &'a InvocationContext<'b>,
    sink: &'a mut dyn OutputSink,
    schemas: Schemas,
    limits: Limits,
    report_schema: crate::assurance::ReportSchema,
    nonce: String,
    descriptor: &'a str,
    invocation_frame: Option<Frame>,
    invocation_sha256: String,
    invocation_written: bool,
    stage: u8,
    terminal: Option<Disposition>,
    inputs: Vec<Input<'b>>,
    outputs: BTreeMap<u64, Output>,
    declarations: Vec<crate::DeclarationStorage>,
    started: BTreeSet<String>,
    queue: VecDeque<Frame>,
    queue_size: u64,
    frames: u64,
    output_bytes: u64,
    report_bytes: u64,
    diagnostics: u64,
    cancel: bool,
    cancel_at: Option<Instant>,
    selected: Instant,
    retained_diagnostics: Vec<Value>,
    diagnostic_storage: u64,
    streaming: bool,
    payload_buffer: Vec<u8>,
    data_metadata: Vec<u8>,
}
impl Session<'_, '_> {
    fn enqueue(&mut self, frame: Frame, priority: bool) -> Result<()> {
        self.frames += 1;
        self.queue_size = self
            .queue_size
            .checked_add(frame.len() as u64)
            .ok_or_else(|| Error::limit("write queue"))?;
        if self.frames > self.limits.frames {
            return Err(Error::limit(format!(
                "transport frames: observed {}, admitted {}; reduce the invocation or increase frame capacity",
                self.frames, self.limits.frames
            )));
        }
        let queue_maximum = self.limits.queue_bytes.min(self.limits.memory_bytes / 8);
        if self.queue_size > queue_maximum {
            return Err(Error::limit(format!(
                "transport write queue bytes: observed {}, admitted {queue_maximum}; reduce frame size",
                self.queue_size
            )));
        }
        queue_frame(&mut self.queue, frame, priority);
        Ok(())
    }
    fn control(&mut self, kind: u8, value: Value) -> Result<()> {
        self.enqueue(Frame::control(kind, &value, &self.limits)?, false)
    }
    fn request(&self) -> &str {
        self.context.invocation.request_id.0
    }
    fn grant(&mut self, id: u64) -> Result<()> {
        let out = self
            .outputs
            .get_mut(&id)
            .ok_or_else(|| protocol("unknown output"))?;
        let remaining = self.declarations[out.declaration]
            .maximum_bytes
            .saturating_sub(out.offset);
        let grant = self
            .limits
            .credit_bytes
            .min(self.limits.queue_bytes)
            .min(remaining);
        if grant != 0 && out.credit == 0 && !out.ended {
            out.credit = grant;
            self.control(
                7,
                json!({"request_id":self.request(),"stream_id":id,"grant_bytes":grant}),
            )?;
        }
        Ok(())
    }
    fn latch_cancel(&mut self) -> Result<()> {
        if !self.cancel {
            self.cancel = true;
            self.cancel_at = Some(Instant::now());
            if self.stage == 2 {
                let frame = Frame::control(
                    10,
                    &json!({"request_id":self.request(),"reason":"caller"}),
                    &self.limits,
                )?;
                self.enqueue(frame, true)?;
            }
        }
        Ok(())
    }
    fn schedule(&mut self) -> Result<()> {
        if self.stage != 2 || self.terminal.is_some() || self.cancel || !self.queue.is_empty() {
            return Ok(());
        }
        // A duplex provider can need output credit before it credits any more input.
        let input_capacity = self
            .limits
            .open_streams
            .saturating_sub(u64::from(self.streaming));
        for i in 0..self.inputs.len() {
            if self.inputs[i].ended {
                continue;
            }
            if !self.inputs[i].begun {
                if self.inputs.iter().filter(|s| s.begun && !s.ended).count() as u64
                    + self.outputs.values().filter(|o| !o.ended).count() as u64
                    >= input_capacity
                {
                    return Ok(());
                }
                self.inputs[i].begun = true;
                return self.control(6, json!({"request_id":self.request(),"stream_id":self.inputs[i].id,"content":{"direction":self.inputs[i].direction,"artifact":self.inputs[i].artifact}}));
            }
            if self.inputs[i].offset == self.inputs[i].artifact.bytes && !self.inputs[i].ending {
                let input = &mut self.inputs[i];
                let digest = input
                    .hash
                    .take()
                    .ok_or_else(|| protocol("input digest state"))?
                    .finish();
                let mut probe = [0u8; 1];
                if digest != input.artifact.sha256.0
                    || self
                        .context
                        .reader
                        .read_at(input.artifact, input.offset, &mut probe)
                        .map_err(|e| provider(format!("input EOF: {e:?}")))?
                        != 0
                {
                    return Err(protocol("input bytes changed"));
                }
                input.ending = true;
                let mut frame = Frame::control(
                    9,
                    &json!({"request_id":self.request(),"stream_id":self.inputs[i].id,"bytes":self.inputs[i].offset,"sha256":digest}),
                    &self.limits,
                )?;
                frame.end = Some(i);
                return self.enqueue(frame, false);
            }
            if self.inputs[i].credit != 0 && !self.inputs[i].ending {
                let input = &mut self.inputs[i];
                let count = input
                    .credit
                    .min(input.artifact.bytes - input.offset)
                    .min(self.limits.frame_bytes)
                    .min(65_536)
                    .min(self.limits.queue_bytes.saturating_sub(29));
                if count == 0 {
                    return Err(Error::limit("data frame queue"));
                }
                // One bounded payload buffer, never a concatenated full frame.
                let mut bytes = std::mem::take(&mut self.payload_buffer);
                bytes.resize(count as usize, 0);
                let n = self
                    .context
                    .reader
                    .read_at(input.artifact, input.offset, &mut bytes)
                    .map_err(|e| provider(format!("input read: {e:?}")))?;
                if n == 0 || n > bytes.len() {
                    return Err(protocol("input reader returned invalid length"));
                }
                bytes.truncate(n);
                let mut metadata = std::mem::take(&mut self.data_metadata);
                metadata.clear();
                metadata.extend_from_slice(&input.id.to_be_bytes());
                metadata.extend_from_slice(&input.offset.to_be_bytes());
                input
                    .hash
                    .as_mut()
                    .ok_or_else(|| protocol("input digest state"))?
                    .update(&bytes);
                input.offset += n as u64;
                input.credit -= n as u64;
                return self.enqueue(Frame::new(8, metadata, bytes, None)?, false);
            }
        }
        Ok(())
    }
    fn receive(&mut self, kind: u8, bytes: &[u8]) -> Result<()> {
        if self.terminal.is_some() {
            return Err(protocol("trailing frame after terminal"));
        }
        let value = control::parse(bytes, &self.limits)?;
        let definition = match kind {
            2 => "HelloAck",
            4 => "Ready",
            5 => "Reject",
            6 => "StreamBegin",
            7 => "Credit",
            9 => "StreamEnd",
            11 => "Complete",
            _ => return Err(protocol("provider sent forbidden frame")),
        };
        self.schemas.check(definition, &value)?;
        if kind == 5 {
            if self.stage > 1
                || (self.stage == 0 && !value["request_id"].is_null())
                || (self.stage == 1 && value["request_id"] != self.request())
            {
                return Err(protocol("rejection lifecycle/request"));
            }
            self.emit_diagnostics(&value["diagnostics"])?;
            self.terminal = Some(disposition(text(&value, "disposition")?)?);
            self.stage = 3;
            return Ok(());
        }
        if self.stage == 0 {
            if kind != 2
                || value["nonce"] != self.nonce
                || value["descriptor_sha256"] != self.descriptor
            {
                return Err(protocol("HELLO_ACK identity/nonce/lifecycle mismatch"));
            }
            // Descriptor advertises the provider limits. ACK must bind precisely
            // those elementwise minima, not silently shrink operation capacity.
            let selected =
                serde_json::to_value(self.limits).map_err(|e| protocol(e.to_string()))?;
            if value.get("limits") != Some(&selected) {
                return Err(protocol("ACK does not contain exact negotiated minima"));
            }
            let frame = self
                .invocation_frame
                .take()
                .ok_or_else(|| protocol("missing prelaunch-admitted INVOKE"))?;
            // Bind the exact invocation object bytes actually sent, excluding
            // only the one-field INVOKE envelope. No second serialization/copy.
            let invocation_bytes = frame
                .metadata
                .strip_prefix(b"{\"invocation\":")
                .and_then(|bytes| bytes.strip_suffix(b"}"))
                .ok_or_else(|| protocol("INVOKE envelope encoding"))?;
            self.invocation_sha256 = regen_core::sha256(invocation_bytes);
            self.enqueue(frame, false)?;
            self.stage = 1;
            self.selected = Instant::now();
            return Ok(());
        }
        if value["request_id"] != self.request() {
            return Err(protocol("request ID mismatch"));
        }
        if self.stage == 1 {
            if kind != 4 {
                return Err(protocol("expected READY"));
            }
            self.stage = 2;
            self.selected = Instant::now();
            return Ok(());
        }
        match kind {
            6 => {
                if !self.streaming && self.inputs.iter().any(|i| !i.ended) {
                    return Err(protocol("nonstreaming operation produced early output"));
                }
                let id = number(&value, "stream_id")?;
                if id == 0 || id % 2 != 1 || self.outputs.contains_key(&id) {
                    return Err(protocol("invalid/reused provider stream ID"));
                }
                let outputs = self.outputs.len() as u64 + 1;
                let streams = outputs + self.inputs.len() as u64;
                let open = self.outputs.values().filter(|o| !o.ended).count() as u64
                    + self.inputs.iter().filter(|i| i.begun && !i.ended).count() as u64
                    + 1;
                for (what, observed, admitted, remedy) in [
                    (
                        "output streams",
                        outputs,
                        self.limits.outputs,
                        "produce fewer outputs",
                    ),
                    (
                        "total streams",
                        streams,
                        self.limits.streams,
                        "use fewer input and output streams",
                    ),
                    (
                        "open streams",
                        open,
                        self.limits.open_streams,
                        "close a stream before starting another",
                    ),
                ] {
                    if observed > admitted {
                        return Err(Error::limit(format!(
                            "executable {what}: observed {observed}, admitted {admitted}; {remedy}"
                        )));
                    }
                }
                let content = &value["content"];
                let report = text(content, "direction")? == "report";
                if !["output", "report"].contains(&text(content, "direction")?) {
                    return Err(protocol("provider input/resource begin"));
                }
                let declaration = &content["declaration"];
                let index = self
                    .declarations
                    .iter()
                    .position(|d| d.id() == declaration["id"].as_str().unwrap_or(""))
                    .ok_or_else(|| protocol("undeclared output"))?;
                let d = &self.declarations[index];
                let expected = d
                    .with_view(|v| serde_json::to_value(v))
                    .map_err(|e| protocol(e.to_string()))?;
                if expected != *declaration
                    || report != (d.kind == "report")
                    || !self.started.insert(d.id().into())
                {
                    return Err(protocol("output declaration mismatch/duplicate"));
                }
                let handle = d.with_view(|v| self.sink.begin(v)).map_err(sink_error)?;
                self.outputs.insert(
                    id,
                    Output {
                        declaration: index,
                        handle,
                        offset: 0,
                        credit: 0,
                        digest: Some(StreamHasher::new()),
                        sha256: None,
                        report,
                        report_content: Vec::new(),
                        ended: false,
                    },
                );
                self.grant(id)?;
            }
            7 => {
                let id = number(&value, "stream_id")?;
                let grant = number(&value, "grant_bytes")?;
                let input = self
                    .inputs
                    .iter_mut()
                    .find(|i| i.id == id)
                    .ok_or_else(|| protocol("credit for unknown input"))?;
                if !input.begun || input.ended {
                    return Err(protocol("credit outside open stream"));
                }
                input.credit = input
                    .credit
                    .checked_add(grant)
                    .ok_or_else(|| protocol("credit overflow"))?;
                if input.credit > self.limits.credit_bytes {
                    return Err(protocol("credit exceeds effective limit"));
                }
            }
            9 => {
                let id = number(&value, "stream_id")?;
                let out = self
                    .outputs
                    .get_mut(&id)
                    .ok_or_else(|| protocol("end for unknown output"))?;
                if out.ended || out.offset != number(&value, "bytes")? {
                    return Err(protocol("stream end length/state mismatch"));
                }
                let digest = out
                    .digest
                    .take()
                    .ok_or_else(|| protocol("digest state"))?
                    .finish();
                if value["sha256"] != digest {
                    return Err(protocol("stream end digest mismatch"));
                }
                out.sha256 = Some(digest);
                out.ended = true;
                if out.report {
                    let mut report_limits = self.limits;
                    report_limits.control_bytes = self.limits.report_bytes;
                    if out
                        .report_content
                        .iter()
                        .find(|byte| !byte.is_ascii_whitespace())
                        == Some(&b'[')
                    {
                        // Array reports have no top-level provenance-map fields;
                        // their complete selected result schema still applies.
                        self.report_schema.validate_bytes(
                            &self.schemas,
                            &out.report_content,
                            &report_limits,
                            self.context.cancellation,
                        )?;
                    } else {
                        let report = control::parse(&out.report_content, &report_limits)?;
                        self.report_schema.validate(&self.schemas, &report)?;
                        let contextual =
                            self.declarations[out.declaration].role == "checked-mappings";
                        self.validate_report(&report, contextual)?;
                    }
                }
                let out = self
                    .outputs
                    .get_mut(&id)
                    .ok_or_else(|| protocol("report state"))?;
                out.report_content = Vec::new();
                self.sink.end(out.handle).map_err(sink_error)?;
            }
            11 => {
                let terminal = disposition(text(&value, "disposition")?)?;
                self.emit_diagnostics(&value["diagnostics"])?;
                self.inventory(
                    &value["outputs"],
                    &value["reports"],
                    terminal == Disposition::Completed,
                )?;
                self.terminal = Some(terminal);
                self.stage = 3;
            }
            _ => return Err(protocol("out-of-state control")),
        }
        Ok(())
    }
    fn data_start(&mut self, metadata: &[u8], length: u64) -> Result<u64> {
        if self.stage != 2 || self.terminal.is_some() || length == 0 || metadata.len() != 16 {
            return Err(protocol("DATA lifecycle/shape"));
        }
        let id = u64::from_be_bytes(
            metadata[..8]
                .try_into()
                .map_err(|_| protocol("stream ID"))?,
        );
        let offset = u64::from_be_bytes(
            metadata[8..]
                .try_into()
                .map_err(|_| protocol("stream offset"))?,
        );
        let out = self
            .outputs
            .get_mut(&id)
            .ok_or_else(|| protocol("DATA without begin"))?;
        if out.ended || offset != out.offset || length > out.credit {
            return Err(protocol("DATA offset/state/zero-credit violation"));
        }
        let end = offset
            .checked_add(length)
            .ok_or_else(|| protocol("DATA offset overflow"))?;
        if end > self.limits.stream_bytes || end > self.declarations[out.declaration].maximum_bytes
        {
            return Err(Error::limit("output stream bytes"));
        }
        let total = if out.report {
            &mut self.report_bytes
        } else {
            &mut self.output_bytes
        };
        *total = total
            .checked_add(length)
            .ok_or_else(|| Error::limit("output sum"))?;
        if *total
            > if out.report {
                self.limits.report_bytes
            } else {
                self.limits.output_bytes
            }
            || self.output_bytes.saturating_add(self.report_bytes) > self.limits.spool_bytes
        {
            return Err(Error::limit("aggregate output/report/spool bytes"));
        }
        out.credit -= length;
        Ok(id)
    }
    fn data(&mut self, id: u64, bytes: &[u8]) -> Result<()> {
        let out = self
            .outputs
            .get_mut(&id)
            .ok_or_else(|| protocol("unknown DATA stream"))?;
        out.offset += bytes.len() as u64;
        out.digest
            .as_mut()
            .ok_or_else(|| protocol("closed digest"))?
            .update(bytes);
        if out.report {
            let maximum = self.limits.report_bytes.min(self.limits.memory_bytes / 512);
            let required = out.report_content.len() as u64 + bytes.len() as u64;
            if required > maximum {
                return Err(Error::limit("report decoding working set"));
            }
            if required > out.report_content.capacity() as u64 {
                let capacity = required
                    .max((out.report_content.capacity() as u64).saturating_mul(2))
                    .min(maximum);
                out.report_content
                    .try_reserve_exact(capacity as usize - out.report_content.len())
                    .map_err(|_| Error::limit("report decoding allocation"))?;
            }
            out.report_content.extend_from_slice(bytes);
        }
        self.sink.write(out.handle, bytes).map_err(sink_error)
    }
    fn inventory(&self, inventory: &Value, reports: &Value, success: bool) -> Result<()> {
        if inventory["request_id"] != self.request() {
            return Err(protocol("inventory request mismatch"));
        }
        if success
            && (self.inputs.iter().any(|i| !i.ended) || self.outputs.values().any(|o| !o.ended))
        {
            return Err(protocol("complete before stream closure"));
        }
        // Unsupported assurance declarations never become an implicit pass.
        if inventory["inverse_mode"] != "primary_output_only"
            || inventory["disclosure_state"] != "unknown"
            || inventory["source_carrying_codec"] != false
            || inventory["disclosures"]
                .as_array()
                .is_none_or(|a| !a.is_empty())
        {
            return Err(Error::new(
                Disposition::Unsupported,
                "assurance",
                "inverse/disclosure reconciliation requires a separately admitted evaluator",
            ));
        }
        let mut ids = BTreeSet::new();
        for entry in inventory["entries"]
            .as_array()
            .ok_or_else(|| protocol("inventory entries"))?
        {
            let a: ArtifactStorage = serde_json::from_value(entry["artifact"].clone())
                .map_err(|e| protocol(e.to_string()))?;
            a.validate()?;
            if !ids.insert(a.id().to_owned()) {
                return Err(protocol("duplicate inventory artifact"));
            }
            let o = self
                .outputs
                .values()
                .find(|o| self.declarations[o.declaration].id() == a.id())
                .ok_or_else(|| protocol("inventory has undeclared artifact"))?;
            let d = &self.declarations[o.declaration];
            if !o.ended
                || a.len() != o.offset
                || Some(a.digest()) != o.sha256.as_deref()
                || a.role() != d.role
                || a.media_type() != d.media_type
                || a.profile().id() != d.profile.id()
                || a.profile().version() != d.profile.version()
                || a.profile().digest() != d.profile.digest()
                || entry["kind"] != d.kind
            {
                return Err(protocol("inventory differs from host-observed stream"));
            }
        }
        if success
            && (ids.len() != self.outputs.len()
                || self
                    .declarations
                    .iter()
                    .any(|d| d.kind == "primary_required" && !ids.contains(d.id())))
        {
            return Err(protocol("incomplete output inventory"));
        }
        for expected in self.context.invocation.expected_outputs {
            let count = self
                .outputs
                .values()
                .filter(|o| self.declarations[o.declaration].role == expected.role.0)
                .count() as u64;
            if success && (count < expected.minimum || count > expected.maximum) {
                return Err(protocol("output cardinality"));
            }
        }
        let mut report_ids = BTreeSet::new();
        for report in reports
            .as_array()
            .ok_or_else(|| protocol("report inventory"))?
        {
            let id = text(report, "id")?;
            if !report_ids.insert(id)
                || !self
                    .outputs
                    .values()
                    .any(|o| o.report && self.declarations[o.declaration].id() == id)
            {
                return Err(protocol("duplicate/undeclared report"));
            }
            let expected = inventory["entries"]
                .as_array()
                .and_then(|a| a.iter().find(|e| e["artifact"]["id"] == id))
                .ok_or_else(|| protocol("report absent from outputs"))?;
            if expected["artifact"] != *report {
                return Err(protocol("report byte binding mismatch"));
            }
        }
        if success && report_ids.len() != self.outputs.values().filter(|o| o.report).count() {
            return Err(protocol("missing report inventory"));
        }
        Ok(())
    }
    fn emit_diagnostics(&mut self, diagnostics: &Value) -> Result<()> {
        for d in diagnostics
            .as_array()
            .ok_or_else(|| protocol("diagnostics"))?
        {
            self.diagnostics += 1;
            if self.diagnostics > self.limits.diagnostics {
                return Err(Error::limit(format!(
                    "executable diagnostics: observed {}, admitted {}; reduce diagnostics per invocation",
                    self.diagnostics, self.limits.diagnostics
                )));
            }
            // Source coordinates are byte-bound, including each unit span.
            self.validate_spans(d)?;
            let encoded = crate::bounded_json(d, self.limits.control_bytes)?;
            self.diagnostic_storage = self
                .diagnostic_storage
                .checked_add((encoded.len() as u64).saturating_mul(96))
                .ok_or_else(|| Error::limit("retained diagnostics"))?;
            if self.diagnostic_storage > self.limits.memory_bytes / 16 {
                return Err(Error::limit("retained diagnostic storage"));
            }
            super::diagnostic::with_view(d, |diagnostic| self.sink.diagnostic(diagnostic))?
                .map_err(sink_error)?;
            self.retained_diagnostics.push(d.clone());
        }
        Ok(())
    }
    fn validate_report(&self, report: &Value, checked_mappings: bool) -> Result<()> {
        if report["format"] != "regen.provenance/1" {
            return Ok(());
        }
        self.schemas.check("ProvenanceMap", report)?;
        if report["invocation_sha256"] != self.invocation_sha256 {
            return Err(protocol("provenance invocation binding"));
        }
        let operation = serde_json::to_value(self.context.invocation.operation)
            .map_err(|e| protocol(e.to_string()))?;
        let contextual =
            checked_mappings && *self.context.invocation.operation.operation == Operation::Compare;
        for edge in report["edges"]
            .as_array()
            .ok_or_else(|| protocol("provenance edges"))?
        {
            if edge["operation"] != operation {
                return Err(protocol("provenance operation binding"));
            }
            if !contextual {
                self.validate_location(&edge["output"], true)?;
                for source in edge["sources"]
                    .as_array()
                    .ok_or_else(|| protocol("provenance sources"))?
                {
                    self.validate_location(source, false)?;
                }
            }
        }
        if contextual {
            super::mapping::validate(self.context, report, &self.limits, &self.schemas, |span| {
                self.validate_spans(span)
            })?;
        }
        Ok(())
    }
    fn validate_location(&self, location: &Value, output: bool) -> Result<()> {
        let known = location["kind"] == "known";
        let span = &location["selector"]["span"];
        let id = if known {
            text(span, "artifact_id")?
        } else {
            text(location, "artifact_id")?
        };
        if output {
            let observed = self
                .outputs
                .values()
                .find(|o| !o.report && o.ended && self.declarations[o.declaration].id() == id)
                .ok_or_else(|| protocol("provenance output artifact"))?;
            if known {
                if span["sha256"].as_str() != observed.sha256.as_deref()
                    || number(span, "start")? > number(span, "end")?
                    || number(span, "end")? > observed.offset
                {
                    return Err(protocol("provenance output span binding/range"));
                }
                let media = &self.declarations[observed.declaration].media_type;
                if media.starts_with("text/") || media == "application/json" {
                    return Err(Error::new(
                        Disposition::Unsupported,
                        "provenance_output_coordinates",
                        "text output scalar/CRLF coordinates require a separately admitted byte reader",
                    ));
                }
            }
        } else {
            if !self.inputs.iter().any(|input| input.artifact.id.0 == id) {
                return Err(protocol("provenance source artifact"));
            }
            if known {
                self.validate_spans(span)?;
            }
        }
        if known && !location["unit"].is_null() {
            let unit = &location["unit"];
            if unit["span"] != *span {
                return Err(protocol("provenance unit span binding"));
            }
            if unit["universe"] != "source_bytes" || unit["universe_version"] != "1.0.0" {
                return Err(Error::new(
                    Disposition::Unsupported,
                    "provenance_unit_universe",
                    "only byte-bound source_bytes/1.0.0 units are reconciled",
                ));
            }
        }
        Ok(())
    }
    fn validate_spans(&self, value: &Value) -> Result<()> {
        if value.get("artifact_id").is_some() && value.get("start").is_some() {
            let id = text(value, "artifact_id")?;
            let artifact = self
                .inputs
                .iter()
                .map(|input| input.artifact)
                .find(|artifact| artifact.id.0 == id)
                .ok_or_else(|| protocol("source span unknown artifact"))?;
            let start = number(value, "start")?;
            let end = number(value, "end")?;
            if value["sha256"] != artifact.sha256.0 || start > end || end > artifact.bytes {
                return Err(protocol("source span binding/range"));
            }
            if artifact.media_type.starts_with("text/") || artifact.media_type == "application/json"
            {
                for offset in [start, end] {
                    let from = offset.saturating_sub(1);
                    let mut bytes = [0u8; 5];
                    let n = self
                        .context
                        .reader
                        .read_at(artifact, from, &mut bytes)
                        .map_err(|_| protocol("span boundary read"))?;
                    let at = (offset - from) as usize;
                    if (at < n && bytes[at] & 0xc0 == 0x80)
                        || (at > 0 && at < n && bytes[at - 1] == b'\r' && bytes[at] == b'\n')
                    {
                        return Err(protocol("span splits scalar/CRLF"));
                    }
                }
            }
        }
        match value {
            Value::Object(o) => {
                for v in o.values() {
                    self.validate_spans(v)?;
                }
            }
            Value::Array(a) => {
                for v in a {
                    self.validate_spans(v)?;
                }
            }
            _ => (),
        }
        Ok(())
    }
}

struct Decoder {
    prefix: [u8; 13],
    prefix_read: usize,
    metadata: Vec<u8>,
    metadata_read: usize,
    payload: u64,
    kind: u8,
    stream: Option<u64>,
    eof: bool,
    metadata_capacity_before: u64,
    rejection: Option<FrameRejection>,
}
impl Decoder {
    fn new() -> Self {
        Self {
            prefix: [0; 13],
            prefix_read: 0,
            metadata: Vec::new(),
            metadata_read: 0,
            payload: 0,
            kind: 0,
            stream: None,
            eof: false,
            metadata_capacity_before: 0,
            rejection: None,
        }
    }
    /// Called only on an actual admission error; accepted frames do not create,
    /// serialize, allocate, or copy a measurement record.
    fn reject(
        &mut self,
        session: &Session<'_, '_>,
        stage: FrameRejectionStage,
        check: FrameRejectionCheck,
        error: Error,
    ) -> Error {
        if self.rejection.is_none() {
            let metadata_length =
                u32::from_be_bytes(self.prefix[1..5].try_into().expect("complete prefix")) as u64;
            let payload_length =
                u64::from_be_bytes(self.prefix[5..13].try_into().expect("complete prefix"));
            let data =
                (self.kind == 8 && self.metadata_read == 16 && metadata_length == 16).then(|| {
                    (
                        u64::from_be_bytes(self.metadata[..8].try_into().expect("DATA ID")),
                        u64::from_be_bytes(self.metadata[8..16].try_into().expect("DATA offset")),
                    )
                });
            let output = data.and_then(|(id, _)| session.outputs.get(&id));
            self.rejection = Some(FrameRejection {
                stage,
                check,
                error_code: error.code,
                kind: self.kind,
                metadata_length,
                payload_length,
                metadata_capacity_before: self.metadata_capacity_before,
                metadata_capacity_at_rejection: self.metadata.capacity() as u64,
                metadata_bytes_consumed: self.metadata_read as u64,
                payload_bytes_consumed: payload_length - self.payload,
                stream_id: data.map(|(id, _)| id),
                offset: data.map(|(_, offset)| offset),
                expected_offset: output.map(|out| out.offset),
                available_credit: output.map(|out| out.credit),
                stream_ended: output.map(|out| out.ended),
                checked_end: data.and_then(|(_, offset)| offset.checked_add(payload_length)),
                declaration_maximum_bytes: output
                    .map(|out| session.declarations[out.declaration].maximum_bytes),
                output_bytes_at_rejection: session.output_bytes,
                report_bytes_at_rejection: session.report_bytes,
                frames_at_rejection: session.frames,
            });
        }
        error
    }
    fn read(
        &mut self,
        input: &mut impl Read,
        session: &mut Session<'_, '_>,
        buffer: &mut [u8],
    ) -> Result<()> {
        if self.eof {
            return Ok(());
        }
        if self.prefix_read < 13 {
            match input.read(&mut self.prefix[self.prefix_read..]) {
                Ok(0) if self.prefix_read == 0 => {
                    self.eof = true;
                    return Ok(());
                }
                Ok(0) => return Err(provider("EOF inside frame prefix")),
                Ok(n) => self.prefix_read += n,
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                    ) =>
                {
                    return Ok(());
                }
                Err(e) => return Err(provider(e.to_string())),
            }
            if self.prefix_read != 13 {
                return Ok(());
            }
            self.kind = self.prefix[0];
            self.metadata_capacity_before = self.metadata.capacity() as u64;
            self.metadata_read = 0;
            let meta = u32::from_be_bytes(
                self.prefix[1..5]
                    .try_into()
                    .map_err(|_| protocol("metadata prefix"))?,
            ) as u64;
            self.payload = u64::from_be_bytes(
                self.prefix[5..13]
                    .try_into()
                    .map_err(|_| protocol("payload prefix"))?,
            );
            if !(1..=11).contains(&self.kind) || session.terminal.is_some() {
                return Err(self.reject(
                    session,
                    FrameRejectionStage::BeforeMetadataResize,
                    FrameRejectionCheck::KindOrTerminal,
                    protocol("reserved/trailing frame kind"),
                ));
            }
            if self.kind == 8 {
                if meta != 16 || self.payload == 0 {
                    return Err(self.reject(
                        session,
                        FrameRejectionStage::BeforeMetadataResize,
                        FrameRejectionCheck::DataShape,
                        protocol("DATA shape"),
                    ));
                }
                if self.payload > session.limits.frame_bytes {
                    return Err(self.reject(
                        session,
                        FrameRejectionStage::BeforeMetadataResize,
                        FrameRejectionCheck::DataFrameLength,
                        Error::limit("DATA frame length"),
                    ));
                }
            } else if self.payload != 0 {
                return Err(self.reject(
                    session,
                    FrameRejectionStage::BeforeMetadataResize,
                    FrameRejectionCheck::ControlPayload,
                    protocol("control has payload"),
                ));
            }
            if meta > session.limits.control_bytes
                || meta.saturating_mul(128) > session.limits.memory_bytes / 2
            {
                return Err(self.reject(
                    session,
                    FrameRejectionStage::BeforeMetadataResize,
                    FrameRejectionCheck::MetadataBound,
                    Error::limit("control frame allocation"),
                ));
            }
            session.frames += 1;
            if session.frames > session.limits.frames {
                return Err(self.reject(
                    session,
                    FrameRejectionStage::BeforeMetadataResize,
                    FrameRejectionCheck::FrameCount,
                    Error::limit("frame count"),
                ));
            }
            self.metadata.resize(meta as usize, 0);
            self.metadata_read = 0;
            self.stream = None;
        }
        if self.metadata_read < self.metadata.len() {
            match input.read(&mut self.metadata[self.metadata_read..]) {
                Ok(0) => return Err(provider("EOF inside metadata")),
                Ok(n) => self.metadata_read += n,
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                    ) =>
                {
                    return Ok(());
                }
                Err(e) => return Err(provider(e.to_string())),
            }
            if self.metadata_read != self.metadata.len() {
                return Ok(());
            }
        }
        if self.kind != 8 {
            if let Err(error) = session.receive(self.kind, &self.metadata) {
                return Err(self.reject(
                    session,
                    FrameRejectionStage::ControlMetadataDispatch,
                    FrameRejectionCheck::ControlMetadata,
                    error,
                ));
            }
            self.prefix_read = 0;
            return Ok(());
        }
        if self.stream.is_none() {
            self.stream = Some(match session.data_start(&self.metadata, self.payload) {
                Ok(id) => id,
                Err(error) => {
                    return Err(self.reject(
                        session,
                        FrameRejectionStage::BeforeDataPayload,
                        FrameRejectionCheck::DataAdmission,
                        error,
                    ));
                }
            });
        }
        let length = (self.payload.min(buffer.len() as u64)) as usize;
        match input.read(&mut buffer[..length]) {
            Ok(0) => return Err(provider("EOF inside raw payload")),
            Ok(n) => {
                session.data(
                    self.stream.ok_or_else(|| protocol("DATA state"))?,
                    &buffer[..n],
                )?;
                self.payload -= n as u64;
            }
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                ) =>
            {
                return Ok(());
            }
            Err(e) => return Err(provider(e.to_string())),
        }
        if self.payload == 0 {
            session.grant(self.stream.ok_or_else(|| protocol("DATA state"))?)?;
            self.prefix_read = 0;
        }
        Ok(())
    }
}
fn caller_config(error: Error) -> Error {
    if error.disposition == Disposition::ProtocolError {
        Error::new(Disposition::InvalidInput, "configuration", error.message)
    } else {
        error
    }
}

struct Guard(Child);
impl Drop for Guard {
    fn drop(&mut self) {
        linux::signal_group(&self.0, 9);
        let _ = self.0.kill();
        let _ = self.0.wait();
        linux::finish(&self.0);
    }
}

#[derive(serde::Serialize)]
struct Invoke<'a> {
    invocation: &'a Value,
}

pub(super) fn invoke(
    provider: &ExecutableProvider<'_>,
    context: &InvocationContext<'_>,
    sink: &mut dyn OutputSink,
) -> Result<Disposition> {
    let invocation = context.invocation;
    let contract = provider.contract();
    let maximum = contract.max_limits();
    let selected_operation = *invocation.operation.operation;
    let operation = provider.operation(selected_operation)?;
    let limits = provider.wire_limits(selected_operation, invocation.limits)?;
    if operation.streaming.0 && limits.open_streams < 2 {
        return Err(Error::limit(format!(
            "duplex open streams: required 2, admitted {}; raise the selected open-stream limit or use another executable",
            limits.open_streams
        )));
    }
    provider.registration.validate(&limits)?;
    if limits.memory_bytes < 32_000_000 || limits.queue_bytes < 1024 {
        return Err(Error::limit("executable metadata/duplex working set"));
    }
    // Include raw storage and worst-case lossy UTF-8 conversion's live buffers.
    if limits.stderr_bytes > limits.memory_bytes / 16 {
        return Err(Error::limit("stderr diagnostic working set"));
    }
    if context.cancellation.is_cancelled() {
        return Ok(Disposition::Cancelled);
    }
    let required = provider.admit_invocation_counts(
        invocation.inputs.len(),
        invocation.resources.resources.len(),
        invocation.expected_outputs,
        &limits,
    )?;
    let schema_binding = invocation.operation.config.schema;
    let config_contract = control::common_contract(schema_binding.id.0)?
        .map(|_| CommonContract::from_binding(schema_binding))
        .transpose()?;
    let schemas = Schemas::for_contract(contract)?;
    let mut declarations = Vec::new();
    let mut add_declaration = |declaration: crate::DeclarationStorage| -> Result<()> {
        if invocation
            .expected_outputs
            .iter()
            .any(|expected| expected.role.0 == declaration.role)
        {
            provider.admit_count(
                "output declarations",
                declarations.len() as u64 + 1,
                limits.outputs,
                maximum.outputs,
            )?;
            declarations.push(declaration);
        }
        Ok(())
    };
    let mut individual = false;
    let mut table = false;
    for resource in invocation.resources.resources {
        if !regen_core::portable_path(resource.logical_id.0)
            || resource
                .base
                .is_some_and(|p| !regen_core::portable_path(p.0))
        {
            return Err(Error::missing("resource escape/ambient lookup refused"));
        }
        if resource.kind != ResourceKind::Data {
            continue;
        }
        match resource.artifact.role.0 {
            crate::OUTPUT_DECLARATION_ROLE if !table => {
                individual = true;
                let bytes = crate::read(
                    context.reader,
                    resource.artifact,
                    limits.control_bytes.min(limits.memory_bytes / 128),
                )?;
                let value = control::parse(&bytes, &limits)?;
                schemas.check("OutputDeclaration", &value)?;
                add_declaration(crate::DeclarationStorage::from_json(&bytes)?)?;
            }
            crate::OUTPUT_DECLARATION_TABLE_ROLE if !table && !individual => {
                table = true;
                if resource.artifact.media_type != crate::OUTPUT_DECLARATION_TABLE_MEDIA
                    || !crate::common_profile(resource.artifact.profile)?
                {
                    return Err(protocol(
                        "output declaration table requires common-schema JSON Lines",
                    ));
                }
                // Decode against the host's declaration population; the executable's
                // lower output count is checked before each declaration is retained.
                let table_limits = Limits {
                    outputs: invocation.limits.outputs,
                    ..limits
                };
                let bytes = crate::read(
                    context.reader,
                    resource.artifact,
                    crate::declaration_table_bytes(&table_limits)
                        .min(limits.memory_bytes / 8)
                        .min(limits.stream_bytes),
                )?;
                let mut charged = 0;
                crate::table_entries(&bytes, &table_limits, &mut charged, |position, entry| {
                    add_declaration(crate::checked_entry(entry, position, &limits, &schemas)?)
                })?;
            }
            crate::OUTPUT_DECLARATION_ROLE | crate::OUTPUT_DECLARATION_TABLE_ROLE => {
                return Err(protocol(
                    "use one output declaration table or individual declarations, not both",
                ));
            }
            _ => {}
        }
    }
    let config = crate::read(
        context.reader,
        invocation.operation.config.artifact,
        limits.control_bytes.min(limits.memory_bytes / 128),
    )?;
    let config_value = control::parse(&config, &limits).map_err(caller_config)?;
    let schema_resource = invocation
        .resources
        .resources
        .iter()
        .find(|r| r.artifact.sha256.0 == schema_binding.sha256.0)
        .ok_or_else(|| Error::missing("offline configuration schema not supplied"))?;
    let schema_bytes = crate::read(
        context.reader,
        schema_resource.artifact,
        limits.control_bytes.min(limits.memory_bytes / 128),
    )?;
    let schema_common = config_contract.is_some();
    if !schema_common
        && [CommonContract::V1, CommonContract::V2]
            .into_iter()
            .any(|version| schema_bytes == version.bytes())
    {
        return Err(Error::missing(
            "common schema bytes require their own binding",
        ));
    }
    let (schema_value, schema_storage) = if schema_common {
        (Value::Null, 0)
    } else {
        control::parse_with_storage(&schema_bytes, &limits).map_err(caller_config)?
    };
    if let Some(config_contract) = config_contract {
        if schema_bytes != config_contract.bytes() {
            return Err(Error::missing(format!(
                "unavailable common schema binding: {}",
                config_contract.id()
            )));
        }
        if config_contract == contract {
            schemas.document(&config_value).map_err(caller_config)?;
        } else {
            Schemas::for_contract(config_contract)?
                .document(&config_value)
                .map_err(caller_config)?;
        }
    } else {
        schemas
            .supplied(&schema_value, &config_value, &[])
            .map_err(caller_config)?;
    }
    let report_schema = if crate::binding_equal(operation.result_schema, schema_binding) {
        crate::assurance::ReportSchema::from_parsed(
            operation.result_schema,
            (!schema_common).then_some((schema_value, schema_storage)),
            invocation.resources,
            context.reader,
            &limits,
            &schemas,
        )?
    } else {
        drop(schema_value);
        crate::assurance::load_report_schema(
            operation.result_schema,
            invocation.resources,
            context.reader,
            &limits,
            &schemas,
        )?
    };
    drop(schema_bytes);
    drop(config_value);
    drop(config);
    let mut inputs = Vec::new();
    let mut ids = BTreeSet::new();
    let mut bytes = 0u64;
    for (artifact, direction) in std::iter::once((invocation.operation.config.artifact, "input"))
        .chain(
            invocation
                .resources
                .resources
                .iter()
                .map(|r| (r.artifact, "resource")),
        )
        .chain(invocation.inputs.iter().map(|a| (*a, "input")))
    {
        regen_core::validate_artifact(artifact)?;
        if control::common_contract(artifact.profile.id.0)?.is_some() {
            CommonContract::from_binding(artifact.profile)?;
        }
        if !ids.insert(artifact.id.0) {
            continue;
        }
        bytes = bytes
            .checked_add(artifact.bytes)
            .ok_or_else(|| Error::limit("input sum"))?;
        if artifact.bytes > limits.stream_bytes {
            return Err(Error::limit(format!(
                "executable input stream bytes: observed {}, admitted {}; reduce the artifact size",
                artifact.bytes, limits.stream_bytes
            )));
        }
        if bytes > limits.input_resource_bytes {
            return Err(Error::limit(format!(
                "executable input/resource bytes: observed {bytes}, admitted {}; reduce the input size",
                limits.input_resource_bytes
            )));
        }
        provider.admit_count(
            "input/resource streams",
            inputs.len() as u64 + 1,
            limits.streams,
            maximum.streams,
        )?;
        let id = (inputs.len() as u64 + 1) * 2;
        inputs.push(Input {
            artifact,
            direction,
            id,
            offset: 0,
            credit: 0,
            begun: false,
            ending: false,
            ended: false,
            hash: Some(StreamHasher::new()),
        });
    }
    provider.admit_count(
        "input/resource and output streams",
        inputs.len() as u64 + required.max(declarations.len() as u64),
        limits.streams,
        maximum.streams,
    )?;
    // Five lifecycle frames plus the two empty-stream boundary frames per
    // input and required output. DATA and credit are checked as they arrive.
    provider.admit_count(
        "minimum invocation frames",
        5 + 2 * (inputs.len() as u64 + required),
        limits.frames,
        maximum.frames,
    )?;
    let invocation_value = provider.wire_invocation(invocation, &limits)?;
    schemas.check("Invocation", &invocation_value)?;
    let invocation_frame = Frame::control(
        3,
        &Invoke {
            invocation: &invocation_value,
        },
        &limits,
    )?;
    drop(invocation_value);
    let queue_maximum = limits.queue_bytes.min(limits.memory_bytes / 8);
    if invocation_frame.len() as u64 > queue_maximum {
        return Err(Error::limit(format!(
            "executable INVOKE queue bytes: observed {}, admitted {queue_maximum}; reduce invocation metadata",
            invocation_frame.len()
        )));
    }
    let (files, actual) = provider.registration.open_members(&limits)?;
    let mut child = Guard(linux::launch(
        &provider.registration.executable,
        &provider.registration.argv,
        &files,
        #[cfg(target_os = "macos")]
        &actual,
        &limits,
        provider.registration.address_space_bytes,
    )?);
    let (mut stdin, mut stdout, mut stderr) = linux::pipes(&mut child.0)?;
    linux::nonblocking(&stdin)?;
    linux::nonblocking(&stdout)?;
    linux::nonblocking(&stderr)?;
    let descriptor_digest = regen_core::sha256(provider.descriptor_bytes);
    let nonce = linux::random_nonce()?;
    let mut s = Session {
        context,
        sink,
        schemas,
        report_schema,
        limits,
        nonce,
        descriptor: &descriptor_digest,
        invocation_frame: Some(invocation_frame),
        invocation_sha256: String::new(),
        invocation_written: false,
        stage: 0,
        terminal: None,
        inputs,
        outputs: BTreeMap::new(),
        declarations,
        started: BTreeSet::new(),
        queue: VecDeque::new(),
        queue_size: 0,
        frames: 0,
        output_bytes: 0,
        report_bytes: 0,
        diagnostics: 0,
        retained_diagnostics: Vec::new(),
        diagnostic_storage: 0,
        streaming: operation.streaming.0,
        payload_buffer: Vec::new(),
        data_metadata: Vec::with_capacity(16),
        cancel: false,
        cancel_at: None,
        selected: Instant::now(),
    };
    s.control(1,json!({"protocol_major":1,"minor_min":0,"minor_max":0,"required_features":["raw-data/1","duplex-credit/1"],"limits":limits,"nonce":s.nonce}))?;
    let mut decoder = Decoder::new();
    let mut buffer = [0u8; 65_536];
    let mut err_buffer = [0u8; 4096];
    let mut stderr_bytes = 0u64;
    let mut stderr_data = Vec::new();
    let mut stderr_eof = false;
    let mut stdin_closed = false;
    let start = Instant::now();
    let mut termination = "cooperative_exit";
    let mut input_bytes_sent = 0u64;
    let result = (|| -> Result<Disposition> {
        loop {
            if context.cancellation.is_cancelled() {
                s.latch_cancel()?;
            }
            if s.cancel && s.stage < 2 {
                return Ok(Disposition::Cancelled);
            }
            if s.cancel_at
                .is_some_and(|at| at.elapsed() >= Duration::from_millis(limits.cancel_grace_ms))
            {
                termination = "cancel_grace_group_kill";
                return Ok(Disposition::Cancelled);
            }
            if start.elapsed() >= Duration::from_millis(limits.wall_ms) {
                return Err(Error::new(
                    Disposition::Timeout,
                    "timeout",
                    "executable wall deadline",
                ));
            }
            if s.stage < 2 && s.selected.elapsed() >= Duration::from_millis(limits.handshake_ms) {
                return Err(Error::new(
                    Disposition::Timeout,
                    "timeout",
                    "executable handshake/admission deadline",
                ));
            }
            if !stdin_closed {
                s.schedule()?;
            }
            #[cfg(target_os = "linux")]
            linux::wait(
                Some(&stdout),
                (!stderr_eof).then_some(&stderr),
                (!s.queue.is_empty()).then_some(&stdin),
            )?;
            #[cfg(not(target_os = "linux"))]
            {
                let mut fds = [
                    linux::PollFd {
                        fd: stdout.as_raw_fd(),
                        events: linux::IN,
                        revents: 0,
                    },
                    linux::PollFd {
                        fd: stderr.as_raw_fd(),
                        events: linux::IN,
                        revents: 0,
                    },
                    linux::PollFd {
                        fd: stdin.as_raw_fd(),
                        events: if s.queue.is_empty() { 0 } else { linux::OUT },
                        revents: 0,
                    },
                ];
                linux::wait(&mut fds)?;
            }
            decoder.read(&mut stdout, &mut s, &mut buffer)?;
            if s.terminal.is_some() || stdin_closed {
                s.queue.clear();
                s.queue_size = 0;
            }
            if !stderr_eof {
                match stderr.read(&mut err_buffer) {
                    Ok(0) => stderr_eof = true,
                    Ok(n) => {
                        stderr_bytes += n as u64;
                        if stderr_bytes > limits.stderr_bytes {
                            return Err(Error::limit("provider stderr"));
                        }
                        stderr_data.extend_from_slice(&err_buffer[..n]);
                    }
                    Err(e)
                        if matches!(
                            e.kind(),
                            io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                        ) => {}
                    Err(e) => return Err(provider_error(e.to_string())),
                }
            }
            let written = if let Some(frame) = s.queue.front_mut() {
                match frame.write(&mut stdin) {
                    Ok(written) => written,
                    Err(error) if error.kind() == io::ErrorKind::BrokenPipe => {
                        // A provider may finish after receiving CANCEL while a
                        // credit grant remains queued. Drain its terminal and
                        // EOF before deciding; unacknowledged input streams
                        // remain incomplete and cannot pass COMPLETE admission.
                        stdin_closed = true;
                        s.queue.clear();
                        s.queue_size = 0;
                        false
                    }
                    Err(error) => return Err(provider_error(error.to_string())),
                }
            } else {
                false
            };
            if written {
                let frame = s
                    .queue
                    .pop_front()
                    .ok_or_else(|| protocol("write queue state"))?;
                s.queue_size -= frame.len() as u64;
                input_bytes_sent += frame.payload.len() as u64;
                if frame.prefix[0] == 3 {
                    s.invocation_written = true;
                }
                if let Some(i) = frame.end {
                    s.inputs[i].ended = true;
                }
                if frame.prefix[0] == 8 {
                    s.payload_buffer = frame.payload;
                    s.data_metadata = frame.metadata;
                }
            }
            if decoder.eof {
                // try_wait only after EOF and stderr EOF; descendants holding a
                // pipe cannot make success precede closure or bypass deadlines.
                if let Some(exit) = child
                    .0
                    .try_wait()
                    .map_err(|e| provider_error(e.to_string()))?
                {
                    if !exit.success() {
                        let phase = if s.terminal.is_some() {
                            "after"
                        } else {
                            "before"
                        };
                        return Err(provider_error(format!(
                            "nonzero exit {phase} terminal frame: {exit}"
                        )));
                    }
                    if s.terminal.is_none() {
                        return Err(provider_error("stdout EOF without terminal"));
                    }
                    if stderr_eof && (stdin_closed || linux::drained(&mut stdin)) {
                        if context.cancellation.is_cancelled() {
                            s.latch_cancel()?;
                        }
                        return Ok(if s.cancel {
                            Disposition::Cancelled
                        } else {
                            s.terminal.ok_or_else(|| protocol("terminal state"))?
                        });
                    }
                }
            }
        }
    })();
    // Retain the decoder's actual error slot before cleanup can itself fail.
    // Identity comes from the already opened closure and fully written INVOKE,
    // never from a provider assertion or a planned invocation.
    let registered_manifest_sha256 = regen_core::sha256(provider.manifest);
    *provider.transport_observation.borrow_mut() = Some(TransportObservation {
        format: "regen.transport-observation/1",
        request_id: regen_core::valid_id(s.request()).then(|| s.request().to_owned()),
        registered_manifest_sha256: registered_manifest_sha256.clone(),
        descriptor_sha256: descriptor_digest.clone(),
        opened_executable_sha256: actual
            .iter()
            .find(|member| member.path == provider.registration.executable)
            .expect("admitted opened executable")
            .sha256
            .clone(),
        invocation_sha256: s.invocation_written.then(|| s.invocation_sha256.clone()),
        effective_limits: limits,
        rejection: decoder.rejection,
    });
    if result.as_ref().is_err() || s.cancel {
        termination = if s.cancel {
            "cancelled_group_termination_requested"
        } else {
            "failure_group_termination_requested"
        };
    }
    let mut termination_signal_accepted = linux::signal_group(&child.0, 15);
    let stop = Instant::now();
    while stop.elapsed() < Duration::from_millis(limits.kill_grace_ms) {
        if child
            .0
            .try_wait()
            .map_err(|e| provider_error(e.to_string()))?
            .is_some()
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    termination_signal_accepted |= linux::signal_group(&child.0, 9);
    let exit = child.0.wait().map_err(|e| provider_error(e.to_string()))?;
    let failure_code = result.as_ref().err().map(|e| e.code);
    let failure_message = result.as_ref().err().map(|e| e.message.clone());
    *provider.observation.borrow_mut() = Some(ProcessObservation {
        registered_manifest_sha256,
        opened_members: actual,
        effective_limits: limits,
        invocation_sha256: s
            .invocation_written
            .then(|| std::mem::take(&mut s.invocation_sha256)),
        address_space_bytes: provider.registration.address_space_bytes,
        native_memory_control: super::NATIVE_MEMORY_CONTROL,
        input_bytes_sent,
        provider_diagnostics: std::mem::take(&mut s.retained_diagnostics),
        failure_code,
        failure_message,
        exit_code: exit.code(),
        termination_signal_accepted,
        root_reaped: true,
        stdout_eof: decoder.eof,
        stderr_bytes,
        stderr_utf8_lossy: String::from_utf8(stderr_data)
            .unwrap_or_else(|error| String::from_utf8_lossy(error.as_bytes()).into_owned()),
        cancelled: s.cancel,
        termination: termination.into(),
        isolation: super::ISOLATION,
        limitations: LOAD_LIMITATION,
    });
    if s.cancel || context.cancellation.is_cancelled() {
        return Ok(Disposition::Cancelled);
    }
    result
}
fn provider_error(message: impl Into<String>) -> Error {
    provider(message)
}

#[cfg(test)]
mod regression_tests {
    use super::*;

    fn pending_cancel(out: &mut impl Write, release: impl FnOnce()) {
        let mut queue = VecDeque::new();
        queue_frame(
            &mut queue,
            Frame::new(7, b"{}".to_vec(), vec![], None).unwrap(),
            false,
        );
        assert!(!queue.front_mut().unwrap().write(out).unwrap());
        assert_eq!(queue.front().unwrap().position, 0);
        queue_frame(
            &mut queue,
            Frame::new(10, b"null".to_vec(), vec![], None).unwrap(),
            true,
        );
        release();
        let deadline = Instant::now() + Duration::from_secs(2);
        while let Some(frame) = queue.front_mut() {
            assert!(
                Instant::now() < deadline,
                "bounded pending write completion"
            );
            if frame.write(out).unwrap() {
                queue.pop_front();
            } else {
                std::thread::sleep(Duration::from_millis(1));
            }
        }
    }
    fn expected_wire() -> Vec<u8> {
        // Independent literal wire oracle: complete CREDIT, then complete CANCEL.
        vec![
            7, 0, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0, b'{', b'}', 10, 0, 0, 0, 4, 0, 0, 0, 0, 0, 0, 0,
            0, b'n', b'u', b'l', b'l',
        ]
    }
    #[test]
    fn cancel_keeps_unacknowledged_front_frame() {
        #[derive(Default)]
        struct Delayed {
            wire: Vec<u8>,
            pending: Option<usize>,
            submitted: bool,
        }
        impl Write for Delayed {
            fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
                if let Some(n) = self.pending.take() {
                    return Ok(n);
                }
                self.wire.extend_from_slice(bytes);
                if !self.submitted {
                    self.submitted = true;
                    self.pending = Some(bytes.len());
                    Err(io::ErrorKind::WouldBlock.into())
                } else {
                    Ok(bytes.len())
                }
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        let mut out = Delayed::default();
        pending_cancel(&mut out, || {});
        assert_eq!(out.wire, expected_wire());
    }
    #[cfg(windows)]
    #[test]
    fn windows_worker_cancel_keeps_pending_frame() {
        use std::sync::{Arc, Mutex, mpsc};
        struct Gated {
            wire: Arc<Mutex<Vec<u8>>>,
            entered: mpsc::SyncSender<()>,
            release: mpsc::Receiver<()>,
            first: bool,
        }
        impl Write for Gated {
            fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
                self.wire.lock().unwrap().extend_from_slice(bytes);
                if self.first {
                    self.first = false;
                    self.entered.send(()).unwrap();
                    self.release.recv_timeout(Duration::from_secs(2)).unwrap();
                }
                Ok(bytes.len())
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        let wire = Arc::new(Mutex::new(Vec::new()));
        let (entered, reached) = mpsc::sync_channel(1);
        let (release, gate) = mpsc::sync_channel(1);
        let mut out = super::super::windows::writer(Gated {
            wire: wire.clone(),
            entered,
            release: gate,
            first: true,
        });
        pending_cancel(&mut out, || {
            reached.recv_timeout(Duration::from_secs(2)).unwrap();
            release.send(()).unwrap();
        });
        assert_eq!(*wire.lock().unwrap(), expected_wire());
    }
    #[test]
    fn configuration_mapping_preserves_other_error_kinds() {
        assert_eq!(
            caller_config(protocol("missing required field")).disposition,
            Disposition::InvalidInput
        );
        let unsupported = Error::new(Disposition::Unsupported, "schema_keyword", "unknown");
        assert_eq!(
            caller_config(unsupported).disposition,
            Disposition::Unsupported
        );
        assert_eq!(
            protocol("bad provider frame").disposition,
            Disposition::ProtocolError
        );
    }
}

#[cfg(test)]
#[path = "transport_measurement_tests.rs"]
mod measurement_tests;
