// SPDX-License-Identifier: Apache-2.0
//! The Model Context Protocol of `regen mcp`, in two eras on one process, as
//! the specification's revision 2026-07-28 allows a server to serve both
//! ("Versioning and Compatibility", backward compatibility with
//! initialization-based versions):
//!
//! - Revision 2026-07-28, stateless ("Base Protocol", statelessness and the
//!   per-request `_meta` fields): a request that names its protocol version in
//!   `_meta` is served on its own, with no handshake. `server/discover`
//!   ("Discovery"), `tools/list` and `tools/call` ("Tools"); every result
//!   carries `resultType` and the server's identity, the two cacheable ones
//!   `ttlMs` and `cacheScope` ("Caching"). Another version is answered with
//!   `UnsupportedProtocolVersionError` and the versions served.
//! - Revisions 2025-11-25 and 2025-06-18, after `initialize`: the handshake,
//!   `notifications/initialized`, `ping`, `tools/list`, `tools/call`.
//!
//! Both: `notifications/cancelled` ("Cancellation"), one message a line
//! ("stdio"). The reading thread answers everything but tool calls itself, so
//! the server stays responsive while a call runs; one worker runs the calls one
//! at a time, with at most four waiting. Nothing is kept between calls but the
//! package identity of the running executable, and the tool list depends on how
//! the operator started the server and on nothing else.
use super::tools;
use super::wire::{self, Line};
use super::*;
use crate::capabilities::{PROTOCOLS, WAITING};
use crate::served::Refused;
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::io::BufRead;
use std::sync::{
    Arc, Condvar, Mutex, MutexGuard, PoisonError,
    atomic::{AtomicBool, Ordering},
};

/// The revision served without a handshake.
const MODERN: &str = PROTOCOLS[0];
/// The revision announced to `initialize`: the newest with a handshake. A client that asks for another is answered with this one.
pub(super) const PROTOCOL: &str = PROTOCOLS[1];
/// The `_meta` keys of a request of the stateless revision.
const VERSION_KEY: &str = "io.modelcontextprotocol/protocolVersion";
const CAPABILITIES_KEY: &str = "io.modelcontextprotocol/clientCapabilities";
/// How long a client may hold the discovery result and the tool list: both are fixed for the life of the process.
const TTL_MS: u64 = 300_000;

struct Job {
    id: Value,
    key: String,
    tool: usize,
    arguments: Value,
    cancelled: Arc<AtomicBool>,
    modern: bool,
}
#[derive(Default)]
struct Calls {
    waiting: VecDeque<Job>,
    running: Option<(String, Arc<AtomicBool>)>,
    closed: bool,
}
struct Shared<W> {
    calls: Mutex<Calls>,
    wake: Condvar,
    output: Mutex<W>,
    failed: AtomicBool,
    rooted: bool,
    server: Value,
}
impl<W: Write> Shared<W> {
    fn calls(&self) -> MutexGuard<'_, Calls> {
        self.calls.lock().unwrap_or_else(PoisonError::into_inner)
    }
    /// Write one whole message. Standard output carries nothing else.
    fn send(&self, message: &[u8]) {
        let mut output = self.output.lock().unwrap_or_else(PoisonError::into_inner);
        if self.failed.load(Ordering::Relaxed) {
            return;
        }
        if output
            .write_all(message)
            .and_then(|()| output.flush())
            .is_err()
        {
            self.failed.store(true, Ordering::Relaxed);
        }
    }
    fn refuse(&self, id: &Value, code: i64, message: &'static str) {
        self.send(&wire::error(id, code, message));
    }
    /// A tool result in the framing of the request's era.
    fn tool(
        &self,
        id: &Value,
        record: &[u8],
        is_error: bool,
        modern: bool,
        attachment: Option<&Value>,
    ) {
        self.send(&wire::tool(
            id,
            record,
            is_error,
            modern.then_some(&self.server),
            attachment,
        ));
    }
}
struct Flag<'a>(&'a AtomicBool);
impl regen_core::Cancellation for Flag<'_> {
    fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

/// Serve until the input ends. Calls already admitted complete first. `root` is the directory the operator
/// fixed at start, under which an artifact may name a file. Returns the exit code.
pub(super) fn serve(
    mut input: impl BufRead,
    output: impl Write + Send + 'static,
    root: Option<HostRoot>,
) -> u8 {
    let server = json!({"name":"regen","title":"ReGen","version":env!("CARGO_PKG_VERSION")});
    let shared = Arc::new(Shared {
        calls: Mutex::default(),
        wake: Condvar::new(),
        output: Mutex::new(output),
        failed: AtomicBool::new(false),
        rooted: root.is_some(),
        server,
    });
    let worker = {
        let shared = Arc::clone(&shared);
        std::thread::spawn(move || work(&shared, root.as_ref()))
    };
    let mut initialized = false;
    while !shared.failed.load(Ordering::Relaxed) {
        match wire::line(&mut input, wire::MAX_MESSAGE) {
            Line::Message(bytes) => receive(&shared, &mut initialized, &bytes),
            Line::TooLong => shared.send(&wire::error(
                &Value::Null,
                wire::INVALID_REQUEST,
                &regen_core::diagnostic::size_message("request exceeds 8 MiB"),
            )),
            Line::End => break,
            Line::Failed => shared.failed.store(true, Ordering::Relaxed),
        }
    }
    shared.calls().closed = true;
    shared.wake.notify_all();
    let stopped = worker.join().is_err();
    if stopped || shared.failed.load(Ordering::Relaxed) {
        2
    } else {
        0
    }
}
/// One line: a request, a notification, or something that is neither.
fn receive<W: Write>(shared: &Shared<W>, initialized: &mut bool, line: &[u8]) {
    if line.iter().all(u8::is_ascii_whitespace) {
        return;
    }
    let Ok(message) = serde_json::from_slice::<Value>(line) else {
        return shared.refuse(&Value::Null, wire::PARSE_ERROR, "Parse error");
    };
    // A batch is not a message of the revisions served.
    let Some(members) = message.as_object() else {
        return shared.refuse(&Value::Null, wire::INVALID_REQUEST, "Invalid Request");
    };
    let id = match members.get("id") {
        None => None,
        Some(id) if id.is_string() || id.as_i64().is_some() || id.as_u64().is_some() => Some(id),
        Some(_) => return shared.refuse(&Value::Null, wire::INVALID_REQUEST, "Invalid Request"),
    };
    let versioned = members.get("jsonrpc").and_then(Value::as_str) == Some("2.0");
    let Some(method) = members
        .get("method")
        .and_then(Value::as_str)
        .filter(|_| versioned)
    else {
        // A response answers a request, and this server sends none: it is dropped. Anything else is not a message.
        if versioned
            && id.is_some()
            && !members.contains_key("method")
            && (members.contains_key("result") || members.contains_key("error"))
        {
            return;
        }
        return shared.refuse(
            id.unwrap_or(&Value::Null),
            wire::INVALID_REQUEST,
            "Invalid Request",
        );
    };
    let params = members.get("params");
    let Some(id) = id else {
        // A notification is never answered. Only a cancellation is acted on.
        if method == "notifications/cancelled"
            && let Some(request) = params.and_then(|params| params.get("requestId"))
        {
            cancel(shared, request);
        }
        return;
    };
    if params.is_some_and(|params| !params.is_object()) {
        return shared.refuse(id, wire::INVALID_PARAMS, "Invalid params");
    }
    // A request that names its protocol version in `_meta` is of the stateless revision and is served on its own.
    // `initialize` always opens the handshake of the earlier revisions.
    let meta = params.and_then(|params| params.get("_meta"));
    if method != "initialize"
        && let Some(version) = meta.and_then(|meta| meta.get(VERSION_KEY))
    {
        return stateless(shared, id, method, params, version, meta);
    }
    match method {
        "ping" => shared.send(&wire::result(id, b"{}")),
        "initialize" if *initialized => {
            shared.refuse(id, wire::INVALID_REQUEST, "already initialized")
        }
        "initialize" => {
            let Some(asked) = params
                .and_then(|params| params.get("protocolVersion"))
                .and_then(Value::as_str)
            else {
                return shared.refuse(id, wire::INVALID_PARAMS, "Invalid params");
            };
            let answer = json!({"protocolVersion":PROTOCOLS[1..].iter().find(|served| **served == asked).unwrap_or(&PROTOCOL),"capabilities":{"tools":{}},"serverInfo":shared.server,"instructions":tools::instructions(shared.rooted)});
            *initialized = true;
            shared.send(&wire::result(
                id,
                &serde_json::to_vec(&answer).unwrap_or_default(),
            ));
        }
        // Without its `_meta` a request of the stateless revision is malformed.
        "server/discover" => shared.refuse(id, wire::INVALID_PARAMS, "Invalid params"),
        "tools/list" | "tools/call" if !*initialized => {
            shared.refuse(id, wire::INVALID_REQUEST, "not initialized")
        }
        // Every tool fits one page; a cursor is one this server never gave.
        "tools/list" if params.is_some_and(|params| params.get("cursor").is_some()) => {
            shared.refuse(id, wire::INVALID_PARAMS, "Invalid params")
        }
        "tools/list" => shared.send(&wire::result(
            id,
            &serde_json::to_vec(&json!({"tools":tools::list(shared.rooted)})).unwrap_or_default(),
        )),
        "tools/call" => admit(shared, id, params, false),
        _ => shared.refuse(id, wire::METHOD_NOT_FOUND, "Method not found"),
    }
}
/// One request of revision 2026-07-28. It states its version and the client's capabilities itself; nothing an earlier request said is used.
fn stateless<W: Write>(
    shared: &Shared<W>,
    id: &Value,
    method: &str,
    params: Option<&Value>,
    version: &Value,
    meta: Option<&Value>,
) {
    // A version is a short token; anything else is not a version and is not repeated.
    let Some(version) = version.as_str().filter(|version| {
        !version.is_empty()
            && version.len() <= 32
            && version
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_'))
    }) else {
        return shared.refuse(id, wire::INVALID_PARAMS, "Invalid params");
    };
    if version != MODERN {
        return shared.send(&wire::error_with(
            id,
            wire::UNSUPPORTED_PROTOCOL_VERSION,
            "Unsupported protocol version",
            &json!({"supported":PROTOCOLS,"requested":version}),
        ));
    }
    if !meta
        .and_then(|meta| meta.get(CAPABILITIES_KEY))
        .is_some_and(Value::is_object)
    {
        return shared.refuse(id, wire::INVALID_PARAMS, "Invalid params");
    }
    let cached = |mut body: Value| {
        body["ttlMs"] = json!(TTL_MS);
        body["cacheScope"] = json!("public");
        shared.send(&wire::complete(
            id,
            &serde_json::to_vec(&body).unwrap_or_default(),
            &shared.server,
        ));
    };
    match method {
        "server/discover" => cached(
            json!({"supportedVersions":PROTOCOLS,"capabilities":{"tools":{}},"instructions":tools::instructions(shared.rooted)}),
        ),
        "tools/list" if params.is_some_and(|params| params.get("cursor").is_some()) => {
            shared.refuse(id, wire::INVALID_PARAMS, "Invalid params")
        }
        "tools/list" => cached(json!({"tools":tools::list(shared.rooted)})),
        "tools/call" => admit(shared, id, params, true),
        // `ping` is not a method of this revision.
        _ => shared.refuse(id, wire::METHOD_NOT_FOUND, "Method not found"),
    }
}
/// Queue a tool call, or say at once why it cannot be queued.
fn admit<W: Write>(shared: &Shared<W>, id: &Value, params: Option<&Value>, modern: bool) {
    let Some(name) = params
        .and_then(|params| params.get("name"))
        .and_then(Value::as_str)
    else {
        return shared.refuse(id, wire::INVALID_PARAMS, "Invalid params");
    };
    let Some(tool) = tools::position(name) else {
        return shared.refuse(id, wire::INVALID_PARAMS, "Unknown tool");
    };
    let arguments = match params.and_then(|params| params.get("arguments")) {
        None => json!({}),
        Some(arguments) if arguments.is_object() => arguments.clone(),
        Some(_) => return shared.refuse(id, wire::INVALID_PARAMS, "Invalid params"),
    };
    let key = id.to_string();
    let mut calls = shared.calls();
    if calls
        .running
        .as_ref()
        .is_some_and(|(running, _)| *running == key)
        || calls.waiting.iter().any(|job| job.key == key)
    {
        drop(calls);
        return shared.refuse(id, wire::INVALID_REQUEST, "request id is in use");
    }
    if calls.waiting.len() + usize::from(calls.running.is_some()) > WAITING {
        drop(calls);
        return shared.tool(
            id,
            &Refused::new(
                "busy",
                Disposition::LimitExceeded,
                "one call runs and four wait; send the call again when one has finished",
            )
            .bytes(),
            true,
            modern,
            None,
        );
    }
    calls.waiting.push_back(Job {
        id: id.clone(),
        key,
        tool,
        arguments,
        cancelled: Arc::default(),
        modern,
    });
    drop(calls);
    shared.wake.notify_one();
}
/// A cancelled request gets no response: a waiting call is dropped, a running one is told to stop and its result discarded.
fn cancel<W: Write>(shared: &Shared<W>, request: &Value) {
    let key = request.to_string();
    let mut calls = shared.calls();
    if let Some(at) = calls.waiting.iter().position(|job| job.key == key) {
        calls.waiting.remove(at);
    } else if let Some((running, cancelled)) = &calls.running
        && *running == key
    {
        cancelled.store(true, Ordering::Relaxed);
    }
}
fn work<W: Write>(shared: &Shared<W>, root: Option<&HostRoot>) {
    let producer = std::cell::OnceCell::new();
    loop {
        let job = {
            let mut calls = shared.calls();
            loop {
                if let Some(job) = calls.waiting.pop_front() {
                    calls.running = Some((job.key.clone(), Arc::clone(&job.cancelled)));
                    break job;
                }
                if calls.closed {
                    return;
                }
                calls = shared
                    .wake
                    .wait(calls)
                    .unwrap_or_else(PoisonError::into_inner);
            }
        };
        let (record, is_error, attachment) =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                tools::call(
                    job.tool,
                    &job.arguments,
                    root,
                    &producer,
                    &Flag(&job.cancelled),
                )
            }))
            .unwrap_or_else(|_| {
                (
                    Refused::new(
                        "internal_error",
                        Disposition::ProviderError,
                        "the call did not complete",
                    )
                    .bytes(),
                    true,
                    None,
                )
            });
        shared.calls().running = None;
        if job.cancelled.load(Ordering::Relaxed) {
            continue;
        }
        shared.tool(
            &job.id,
            &record,
            is_error,
            job.modern,
            attachment.as_ref().map(served::Attachment::item).as_ref(),
        );
    }
}
