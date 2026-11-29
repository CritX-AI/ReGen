// SPDX-License-Identifier: Apache-2.0
#![cfg_attr(regen_api_no_source, doc(html_no_source))]
//! Native build authority and inventory-only views.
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
pub mod watch;
pub use inventory::{Generation, Installation, Resource, Route, validate_route};
use regen_core::{Error, Result, sha256};
use serde::Serialize;
use std::sync::{Arc, Mutex};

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
                    body: resource.body.clone(),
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
    pub length: u64,
    pub sha256: String,
    pub body: Arc<[u8]>,
}
impl Response {
    fn bytes(mime: &str, body: Arc<[u8]>) -> Self {
        Self {
            status: 200,
            media_type: mime.into(),
            length: body.len() as u64,
            sha256: sha256(&body),
            body,
        }
    }
    fn error(status: u16, message: &'static str) -> Self {
        let mut result = Self::bytes("text/plain; charset=utf-8", Arc::from(message.as_bytes()));
        result.status = status;
        result
    }
}
