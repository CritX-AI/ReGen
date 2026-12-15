// SPDX-License-Identifier: Apache-2.0
//! JSON-RPC 2.0 over newline-delimited standard input and output: one message
//! a line, bounded on the way in, and written whole on the way out. A record
//! goes into a tool result as the bytes the command wrote, never re-encoded.
use serde_json::{Value, json};
use std::io::BufRead;

/// The most bytes one request line may hold.
pub(super) const MAX_MESSAGE: usize = crate::capabilities::MAX_MESSAGE;
pub(super) const PARSE_ERROR: i64 = -32700;
pub(super) const INVALID_REQUEST: i64 = -32600;
pub(super) const METHOD_NOT_FOUND: i64 = -32601;
pub(super) const INVALID_PARAMS: i64 = -32602;
/// Revision 2026-07-28, base protocol, error codes: the request names a protocol version this server does not serve.
pub(super) const UNSUPPORTED_PROTOCOL_VERSION: i64 = -32022;

pub(super) enum Line {
    Message(Vec<u8>),
    TooLong,
    End,
    Failed,
}
/// Read one line without its newline. A line over `maximum` is skipped to its end and reported, so the next line is read as usual.
pub(super) fn line(input: &mut impl BufRead, maximum: usize) -> Line {
    let (mut line, mut over) = (Vec::new(), false);
    loop {
        let buffer = match input.fill_buf() {
            Ok(buffer) => buffer,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => return Line::Failed,
        };
        if buffer.is_empty() {
            return if over {
                Line::TooLong
            } else if line.is_empty() {
                Line::End
            } else {
                Line::Message(line)
            };
        }
        let (taken, ended) = match buffer.iter().position(|byte| *byte == b'\n') {
            Some(at) => (at, true),
            None => (buffer.len(), false),
        };
        if !over {
            if line.len() + taken > maximum {
                (line, over) = (Vec::new(), true);
            } else {
                line.extend_from_slice(&buffer[..taken]);
            }
        }
        input.consume(taken + usize::from(ended));
        if ended {
            return if over {
                Line::TooLong
            } else {
                Line::Message(line)
            };
        }
    }
}
fn envelope(id: &Value, member: &str, body: &[u8]) -> Vec<u8> {
    let mut line = br#"{"jsonrpc":"2.0","id":"#.to_vec();
    line.extend(serde_json::to_vec(id).unwrap_or_else(|_| b"null".to_vec()));
    line.extend(format!(",\"{member}\":").into_bytes());
    line.extend_from_slice(body);
    line.extend_from_slice(b"}\n");
    line
}
/// A response whose result is `body`, a JSON value already encoded on one line.
pub(super) fn result(id: &Value, body: &[u8]) -> Vec<u8> {
    envelope(id, "result", body)
}
/// A protocol error. The message is fixed text: nothing of the request is repeated.
pub(super) fn error(id: &Value, code: i64, message: &str) -> Vec<u8> {
    envelope(
        id,
        "error",
        &serde_json::to_vec(&json!({"code":code,"message":message}))
            .unwrap_or_else(|_| b"null".to_vec()),
    )
}
/// A protocol error with the data its code defines.
pub(super) fn error_with(id: &Value, code: i64, message: &'static str, data: &Value) -> Vec<u8> {
    envelope(
        id,
        "error",
        &serde_json::to_vec(&json!({"code":code,"message":message,"data":data}))
            .unwrap_or_else(|_| b"null".to_vec()),
    )
}
/// A result of revision 2026-07-28: `body`, an encoded JSON object, led by `resultType` and the server's identity.
pub(super) fn complete(id: &Value, body: &[u8], server: &Value) -> Vec<u8> {
    let mut line = br#"{"resultType":"complete","_meta":"#.to_vec();
    line.extend(
        serde_json::to_vec(&json!({"io.modelcontextprotocol/serverInfo":server}))
            .unwrap_or_else(|_| b"{}".to_vec()),
    );
    if body.len() > 2 {
        line.push(b',');
    }
    line.extend_from_slice(body.get(1..).unwrap_or(b"}"));
    result(id, &line)
}
/// A tool result: the record as structured content, byte for byte, and the same bytes as text; a conversion's
/// companion follows as an embedded resource. With `server` it is a result of revision 2026-07-28.
pub(super) fn tool(
    id: &Value,
    record: &[u8],
    is_error: bool,
    server: Option<&Value>,
    attachment: Option<&Value>,
) -> Vec<u8> {
    let text =
        serde_json::to_vec(&String::from_utf8_lossy(record)).unwrap_or_else(|_| b"\"\"".to_vec());
    let mut body = br#"{"content":[{"type":"text","text":"#.to_vec();
    body.extend(text);
    body.push(b'}');
    if let Some(item) = attachment {
        body.push(b',');
        body.extend(serde_json::to_vec(item).unwrap_or_else(|_| b"null".to_vec()));
    }
    body.extend_from_slice(br#"],"structuredContent":"#);
    body.extend_from_slice(record);
    body.extend_from_slice(if is_error {
        &br#","isError":true}"#[..]
    } else {
        &br#","isError":false}"#[..]
    });
    match server {
        Some(server) => complete(id, &body, server),
        None => result(id, &body),
    }
}
