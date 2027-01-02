// SPDX-License-Identifier: Apache-2.0
//! Optional maintained Hyper HTTP/1 parser, Tokio transport, Axum bodies.
//! No TLS, H2, proxy trust, browser build dispatch or filesystem router.
use crate::{Response, ServedFile, View, watch::Cancel};
use axum::{
    body::{Body, Bytes},
    http::{Request, Response as HttpResponse, header},
};
use hyper::{
    body::{Frame, Incoming, SizeHint},
    server::conn::http1,
    service::service_fn,
};
use regen_core::{Cancellation, Error, Result};
use std::{
    convert::Infallible,
    net::SocketAddr,
    pin::Pin,
    task::{Context, Poll},
    time::Duration,
};

/// The bytes of an installed file, read in bounded chunks as the client takes them.
struct FileBody {
    file: ServedFile,
    remaining: u64,
}
const FILE_CHUNK: u64 = 64 * 1024;
impl hyper::body::Body for FileBody {
    type Data = Bytes;
    type Error = std::io::Error;
    fn poll_frame(
        self: Pin<&mut Self>,
        _: &mut Context<'_>,
    ) -> Poll<Option<std::result::Result<Frame<Bytes>, std::io::Error>>> {
        let this = self.get_mut();
        if this.remaining == 0 {
            return Poll::Ready(None);
        }
        let size = usize::try_from(this.remaining.min(FILE_CHUNK)).unwrap_or(64 * 1024);
        let mut chunk = vec![0; size];
        if let Err(error) = this.file.read_exact_at(this.file.offset, &mut chunk) {
            this.remaining = 0;
            return Poll::Ready(Some(Err(error)));
        }
        this.remaining -= size as u64;
        this.file.offset += size as u64;
        Poll::Ready(Some(Ok(Frame::data(Bytes::from(chunk)))))
    }
    fn is_end_stream(&self) -> bool {
        self.remaining == 0
    }
    fn size_hint(&self) -> SizeHint {
        SizeHint::with_exact(self.remaining)
    }
}
/// One `bytes=` range of a file of `total` bytes: `Some(Ok((first, last)))` to send,
/// `Some(Err(()))` when it cannot be satisfied, `None` to send the whole file
/// (no header, another unit, several ranges or a spelling this does not read).
fn byte_range(header: Option<&str>, total: u64) -> Option<std::result::Result<(u64, u64), ()>> {
    let spec = header?.strip_prefix("bytes=")?.trim();
    if spec.contains(',') {
        return None;
    }
    let (first, last) = spec.split_once('-')?;
    let number = |text: &str| -> Option<u64> {
        (!text.is_empty() && text.bytes().all(|b| b.is_ascii_digit()))
            .then(|| text.parse().ok())
            .flatten()
    };
    let range = match (first.trim(), last.trim()) {
        ("", suffix) => {
            let suffix = number(suffix)?;
            if suffix == 0 || total == 0 {
                return Some(Err(()));
            }
            (total.saturating_sub(suffix), total - 1)
        }
        (first, "") => (number(first)?, total.saturating_sub(1)),
        (first, last) => {
            let (first, last) = (number(first)?, number(last)?);
            if last < first {
                return None;
            }
            (first, last.min(total.saturating_sub(1)))
        }
    };
    if total == 0 || range.0 >= total {
        return Some(Err(()));
    }
    Some(Ok(range))
}
use tokio::{net::TcpListener, task::JoinSet};

/// Routing only; all transports share the same native Host/Origin/body guards.
pub trait Responder: Clone + Send + Sync + 'static {
    fn respond(&self, method: &str, path: &str) -> Result<Response>;
    /// Only top-level browser GET navigations can offer a live preview instead
    /// of an expired snapshot. Subresources and programmatic reads stay exact.
    ///
    /// # Errors
    /// Returns the underlying read or inventory verification error.
    fn document(&self, path: &str) -> Result<(Response, Option<String>)> {
        Ok((self.respond("GET", path)?, None))
    }
}
impl Responder for View {
    fn respond(&self, method: &str, path: &str) -> Result<Response> {
        View::respond(self, method, path)
    }
}
#[derive(Clone, Debug)]
pub struct Config {
    pub address: SocketAddr,
}
impl Config {
    pub fn validate(&self) -> Result<()> {
        if !self.address.ip().is_loopback() {
            return Err(Error::invalid("view_bind", "numeric loopback IP required"));
        }
        Ok(())
    }
    pub fn authority(&self) -> String {
        self.address.to_string()
    }
}
fn wire(response: Response, head: bool) -> HttpResponse<Body> {
    let mut result = HttpResponse::new(());
    *result.status_mut() = axum::http::StatusCode::from_u16(response.status)
        .unwrap_or(axum::http::StatusCode::INTERNAL_SERVER_ERROR);
    let headers = result.headers_mut();
    let mut content_type = response.media_type;
    if !content_type.contains(';')
        && (content_type.starts_with("text/")
            || content_type.ends_with("+xml")
            || content_type.ends_with("+json")
            || matches!(
                content_type.as_str(),
                "application/javascript"
                    | "application/json"
                    | "application/jsonl"
                    | "application/x-ndjson"
                    | "application/yaml"
                    | "application/toml"
                    | "application/xml"
            ))
    {
        content_type.push_str("; charset=utf-8");
    }
    if let Ok(value) = content_type.parse() {
        headers.insert(header::CONTENT_TYPE, value);
    }
    if let Ok(value) = response.length.to_string().parse() {
        headers.insert(header::CONTENT_LENGTH, value);
    }
    if let Ok(value) = format!("\"sha256:{}\"", response.sha256).parse() {
        headers.insert(header::ETAG, value);
    }
    headers.insert(
        header::CACHE_CONTROL,
        header::HeaderValue::from_static("no-store"),
    );
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        header::HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        header::REFERRER_POLICY,
        header::HeaderValue::from_static("no-referrer"),
    );
    headers.insert(
        header::CONNECTION,
        header::HeaderValue::from_static("close"),
    );
    if response.status == 405 {
        headers.insert(header::ALLOW, header::HeaderValue::from_static("GET, HEAD"));
    }
    if let Some(file) = &response.file {
        headers.insert(
            header::ACCEPT_RANGES,
            header::HeaderValue::from_static("bytes"),
        );
        let range = match response.status {
            206 => Some(format!(
                "bytes {}-{}/{}",
                file.offset,
                file.offset + response.length.saturating_sub(1),
                file.total
            )),
            416 => Some(format!("bytes */{}", file.total)),
            _ => None,
        };
        if let Some(value) = range.and_then(|range| range.parse().ok()) {
            headers.insert(header::CONTENT_RANGE, value);
        }
    }
    // HEAD carries the same headers as GET, without constructing its body.
    result.map(|()| {
        if head {
            return Body::empty();
        }
        match response.file {
            Some(file) if matches!(response.status, 200 | 206) => Body::new(FileBody {
                file,
                remaining: response.length,
            }),
            _ => Body::from(Bytes::from_owner(response.body)),
        }
    })
}
fn route<R: Responder>(
    view: &R,
    authority: &str,
    request: Request<Incoming>,
) -> HttpResponse<Body> {
    let head = request.method() == axum::http::Method::HEAD;
    let wire = |response| wire(response, head);
    let headers = request.headers();
    let valid_host = headers.get_all(header::HOST).iter().count() == 1
        && headers.get(header::HOST).and_then(|h| h.to_str().ok()) == Some(authority);
    let header_bytes: usize = headers
        .iter()
        .map(|(k, v)| k.as_str().len() + v.as_bytes().len() + 4)
        .sum();
    let origin = format!("http://{authority}");
    let invalid_origin = headers
        .get(header::ORIGIN)
        .is_some_and(|v| v.as_bytes() != origin.as_bytes());
    let invalid_target = request.uri().authority().is_some()
        || request.uri().scheme().is_some()
        || request.uri().query().is_some();
    if !valid_host || invalid_origin || invalid_target || header_bytes > 8192 {
        return wire(Response::error(400, "Invalid request"));
    }
    // Reject writes before inspecting any body. No route can dispatch a build.
    if !matches!(request.method().as_str(), "GET" | "HEAD") {
        return wire(Response::error(405, "Method not allowed"));
    }
    let has_body = headers.contains_key(header::TRANSFER_ENCODING)
        || headers.get_all(header::CONTENT_LENGTH).iter().count() > 1
        || headers
            .get(header::CONTENT_LENGTH)
            .is_some_and(|v| v.as_bytes() != b"0");
    if has_body {
        return wire(Response::error(413, "Request body not allowed"));
    }
    let path = request.uri().path();
    let navigation = !head
        && headers
            .get("sec-fetch-dest")
            .is_some_and(|v| v == "document")
        && headers
            .get("sec-fetch-mode")
            .is_some_and(|v| v == "navigate");
    let result = if navigation {
        view.document(path)
    } else {
        view.respond(request.method().as_str(), path)
            .map(|response| (response, None))
    };
    match result {
        Ok((response, Some(location))) => {
            let Ok(value) = location.parse() else {
                return wire(Response::error(503, "View unavailable"));
            };
            let mut result = wire(response);
            result.headers_mut().insert(header::LOCATION, value);
            result
        }
        Ok((mut response, None)) => {
            // A file from the installation honours one byte range, as a
            // browser asks for one to seek in a video.
            if response.status == 200
                && let Some(file) = response.file.as_mut()
            {
                let header = request
                    .headers()
                    .get(header::RANGE)
                    .and_then(|v| v.to_str().ok());
                match byte_range(header, file.total) {
                    Some(Ok((first, last))) => {
                        response.status = 206;
                        file.offset = first;
                        response.length = last - first + 1;
                    }
                    Some(Err(())) => {
                        response.status = 416;
                        response.length = 0;
                    }
                    None => {}
                }
            }
            wire(response)
        }
        Err(_) => wire(Response::error(503, "View unavailable")),
    }
}
/// Bounded 16 connections; max 32 headers, 16KiB parser buffer, 8KiB admitted
/// header bytes, zero body, one request per connection, five-second total I/O
/// deadline. Cancellation closes acceptance and aborts remaining connections.
pub struct Bound {
    config: Config,
    listener: TcpListener,
}
impl std::fmt::Debug for Bound {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Bound").finish_non_exhaustive()
    }
}
impl Bound {
    /// The actual listener address, including an OS-selected ephemeral port.
    pub fn address(&self) -> SocketAddr {
        self.config.address
    }
}
pub async fn bind(config: Config) -> Result<Bound> {
    config.validate()?;
    let listener = TcpListener::bind(config.address)
        .await
        .map_err(|_| Error::invalid("view_bind", "configured loopback address unavailable"))?;
    let address = listener
        .local_addr()
        .map_err(|_| Error::invalid("view_bind", "bound loopback address unavailable"))?;
    Ok(Bound {
        config: Config { address },
        listener,
    })
}
pub async fn serve(config: Config, view: View, cancellation: Cancel) -> Result<()> {
    serve_bound(bind(config).await?, view, cancellation).await
}
pub async fn serve_bound<R: Responder>(bound: Bound, view: R, cancellation: Cancel) -> Result<()> {
    let Bound { config, listener } = bound;
    let mut connections = JoinSet::new();
    let authority = config.authority();
    while !cancellation.is_cancelled() {
        tokio::select! {
            incoming = listener.accept() => {
                let (stream, peer) = incoming.map_err(|_| Error::invalid("view_accept", "listener failed"))?;
                if !peer.ip().is_loopback() { continue; }
                if connections.len() >= 16 { continue; }
                let view = view.clone(); let authority = authority.clone();
                connections.spawn(async move {
                    let service = service_fn(move |request| {
                        let response = route(&view, &authority, request);
                        async move { Ok::<_, Infallible>(response) }
                    });
                    let mut builder = http1::Builder::new();
                    builder.keep_alive(false).max_headers(32).max_buf_size(16 * 1024);
                    let _ = tokio::time::timeout(Duration::from_secs(5), builder.serve_connection(hyper_util::rt::TokioIo::new(stream), service)).await;
                });
            },
            _ = connections.join_next(), if !connections.is_empty() => {},
            _ = tokio::time::sleep(Duration::from_millis(25)) => {},
        }
    }
    drop(listener);
    connections.abort_all();
    while connections.join_next().await.is_some() {}
    Ok(())
}

#[cfg(test)]
#[path = "http_tests.rs"]
mod tests;
