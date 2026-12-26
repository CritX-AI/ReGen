// SPDX-License-Identifier: Apache-2.0
#![cfg_attr(regen_api_no_source, doc(html_no_source))]
#![cfg_attr(
    test,
    expect(
        dead_code_pub_in_binary,
        reason = "J-TEST: the unit test binary has no downstream callers of the library's public API"
    )
)]
//! Watch selected sources and serve the last successful build while you edit.
//!
//! For the `regen` command, install [`regen-cli`](https://crates.io/crates/regen-cli)
//! with `cargo install --locked regen-cli`. See the [installation guide](https://regen.critx.ai/guide/start/#install).
pub mod directory;
#[cfg(feature = "editor")]
pub mod editor;
#[cfg(feature = "http")]
pub mod http;
mod inventory;
#[cfg(feature = "ordinary")]
pub mod ordinary;
#[cfg(feature = "http")]
mod preview;
pub mod service;
#[cfg(feature = "inspection")]
pub mod service_inventory;
#[cfg(feature = "http")]
pub mod service_run;
mod snapshot;
pub mod watch;
pub use inventory::{
    Copied, Generation, Installation, MAX_COPIES, Resource, Route, validate_route,
};
use regen_core::{Error, Result, sha256};
use serde::Serialize;
use std::sync::{Arc, Mutex};

/// Dedicated worker entry point for the browser model host.
#[cfg(not(test))]
pub const MODEL_WORKER: &[u8] = include_bytes!("../browser/model-worker.mjs");
pub const STATUS_PATH: &str = "/__regen/status.json";
pub const CLIENT_PATH: &str = "/__regen/client.js";
pub const MAX_GENERATION_BYTES: u64 = 8 * 1024 * 1024;
pub(crate) fn view_id(value: &str) -> bool {
    regen_core::valid_id(value)
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Idle,
    Started,
    Failed,
    Installed,
    Uncertain,
    Cancelled,
    Obsolete,
}
#[derive(Clone, Debug, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Installed {
    pub build_id: String,
    pub descriptor_sha256: String,
    pub inventory_sha256: String,
    pub entry: String,
    pub source_sha256: Vec<String>,
}
#[derive(Clone, Debug, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Status {
    pub format: &'static str,
    pub launch_id: String,
    pub build_epoch: String,
    pub attempt_sequence: u64,
    pub event_sequence: u64,
    pub latest_attempt: Outcome,
    /// Closed public diagnostic; never a provider error, source path or payload.
    pub diagnostic: &'static str,
    pub last_installed: Option<Installed>,
    pub disposable: bool,
    /// Exact selected bytes in native inventory order; source paths are private.
    pub source_sha256: Vec<String>,
}
pub(crate) struct State {
    status: Status,
    generation: Option<Arc<Generation>>,
    watch_attached: bool,
}
#[derive(Clone)]
pub struct View {
    pub(crate) state: Arc<Mutex<State>>,
}
impl std::fmt::Debug for View {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("View").finish_non_exhaustive()
    }
}
#[derive(Clone, Copy, Debug)]
pub enum Mode {
    ReadOnly,
    Disposable,
}
impl View {
    pub fn new(launch: &str, epoch: &str, mode: Mode) -> Result<Self> {
        if !view_id(launch) || !view_id(epoch) || epoch.len() > 100 {
            return Err(Error::invalid(
                "view_epoch",
                "explicit canonical launch and bounded epoch required",
            ));
        }
        #[cfg(not(feature = "refresh"))]
        if matches!(mode, Mode::Disposable) {
            return Err(Error::missing("disposable mode requires refresh feature"));
        }
        Ok(Self {
            state: Arc::new(Mutex::new(State {
                status: Status {
                    format: "regen.disposable-view-status/1",
                    launch_id: launch.into(),
                    build_epoch: epoch.into(),
                    attempt_sequence: 0,
                    event_sequence: 0,
                    latest_attempt: Outcome::Idle,
                    diagnostic: "not_built",
                    last_installed: None,
                    disposable: matches!(mode, Mode::Disposable),
                    source_sha256: Vec::new(),
                },
                generation: None,
                watch_attached: false,
            })),
        })
    }
    pub fn status(&self) -> Result<Status> {
        Ok(self
            .state
            .lock()
            .map_err(|_| Error::invalid("view_lock", "status unavailable"))?
            .status
            .clone())
    }
    pub fn status_json(&self) -> Result<Vec<u8>> {
        encode(&self.status()?)
    }
    /// The only routing surface, reusable by an external server adapter. No
    /// filesystem fallback, conditional/range shortcuts, commands or writes.
    pub fn respond(&self, method: &str, path: &str) -> Result<Response> {
        if !matches!(method, "GET" | "HEAD") {
            return Ok(Response::error(405, "Method not allowed"));
        }
        if path.len() > 768 || path.contains(['?', '#', '%', '\\']) {
            let mut response = Response::error(400, "Invalid path");
            if method == "HEAD" {
                response.body = Arc::from([]);
            }
            return Ok(response);
        }
        #[cfg(feature = "http")]
        if let Some(mut response) = preview::response(path) {
            if method == "HEAD" {
                response.body = Arc::from([]);
            }
            return Ok(response);
        }
        let (status, generation) = {
            let state = self
                .state
                .lock()
                .map_err(|_| Error::invalid("view_lock", "status unavailable"))?;
            (state.status.clone(), state.generation.clone())
        };
        let mut response = if path == STATUS_PATH {
            Response::bytes("application/json", encode(&status)?.into())
        } else if path == CLIENT_PATH {
            #[cfg(feature = "refresh")]
            {
                if status.disposable {
                    Response::bytes(
                        "text/javascript; charset=utf-8",
                        Arc::from(include_bytes!("client.js").as_slice()),
                    )
                } else {
                    Response::error(404, "Not found")
                }
            }
            #[cfg(not(feature = "refresh"))]
            {
                Response::error(404, "Not found")
            }
        } else if let Some(generation) = generation {
            let prefix = format!("/g/{}/", generation.build_id);
            // Admission sealed these private immutable Arc bytes. Do not hash
            // every unrelated resource again for each GET, HEAD or missing URL.
            if path == format!("{prefix}descriptor.json") {
                Response {
                    status: 200,
                    media_type: "application/json".into(),
                    length: generation.descriptor.len() as u64,
                    sha256: generation.descriptor_sha256.clone(),
                    body: generation.descriptor.clone(),
                    file: None,
                }
            } else if let Some(resource) = path
                .strip_prefix(&prefix)
                .and_then(|p| generation.resources.iter().find(|r| r.path == p))
            {
                Response {
                    status: 200,
                    media_type: resource.media_type.clone(),
                    length: resource.bytes,
                    sha256: resource.sha256.clone(),
                    body: resource.shared_body().unwrap_or_default(),
                    file: resource.file().cloned(),
                }
            } else if let Some(installed) = path
                .strip_prefix(&prefix)
                .and_then(|p| generation.files.iter().find(|f| f.copied.path == p))
            {
                // Never resolve an installation path while serving a request.
                Response {
                    status: 200,
                    media_type: installed.copied.media_type.clone(),
                    length: installed.copied.bytes,
                    sha256: installed.copied.sha256.clone(),
                    body: Arc::from([]),
                    file: Some(installed.file.clone()),
                }
            } else {
                Response::error(404, "Not found")
            }
        } else {
            Response::error(503, "No installed generation")
        };
        if method == "HEAD" {
            response.body = Arc::from([]);
        }
        Ok(response)
    }
}
pub(crate) fn encode<T: Serialize>(value: &T) -> Result<Vec<u8>> {
    let mut writer = regen_core::BoundedBytes::new(262_144);
    serde_json::to_writer(&mut writer, value).map_err(|_| Error::limit("view status bytes"))?;
    Ok(writer.into_bytes())
}
#[derive(Clone, Debug)]
pub struct Response {
    pub status: u16,
    pub media_type: String,
    /// The bytes sent: the body's length, or the length of the file range.
    pub length: u64,
    pub sha256: String,
    pub body: Arc<[u8]>,
    /// A file sent from the installation instead of `body`.
    pub file: Option<ServedFile>,
}
/// Bytes of an installed file, sent from `offset` for the response's length.
#[derive(Clone, Debug)]
pub struct ServedFile {
    snapshot: snapshot::Snapshot,
    start: u64,
    #[cfg(feature = "http")]
    offset: u64,
    total: u64,
}
impl ServedFile {
    /// Read from this generation's immutable slice. Never cross into another file.
    ///
    /// # Errors
    /// Returns [`std::io::ErrorKind::UnexpectedEof`] if the requested range exceeds
    /// the file, or an I/O error if the snapshot cannot be read.
    pub fn read_exact_at(&self, offset: u64, bytes: &mut [u8]) -> std::io::Result<()> {
        if offset
            .checked_add(bytes.len() as u64)
            .is_none_or(|end| end > self.total)
        {
            return Err(std::io::ErrorKind::UnexpectedEof.into());
        }
        self.snapshot.read(self.start + offset, bytes)
    }
}
impl Response {
    fn bytes(mime: &str, body: Arc<[u8]>) -> Self {
        Self {
            status: 200,
            media_type: mime.into(),
            length: body.len() as u64,
            sha256: sha256(&body),
            body,
            file: None,
        }
    }
    fn error(status: u16, message: &'static str) -> Self {
        let mut result = Self::bytes("text/plain; charset=utf-8", Arc::from(message.as_bytes()));
        result.status = status;
        result
    }
}
