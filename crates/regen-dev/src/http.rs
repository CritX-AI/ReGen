// SPDX-License-Identifier: Apache-2.0
//! Optional maintained Hyper HTTP/1 parser, Tokio transport, Axum bodies.
//! No TLS, H2, proxy trust, browser build dispatch or filesystem router.
use crate::{Response, View, watch::Cancel};
use axum::{
    body::{Body, Bytes},
    http::{Request, Response as HttpResponse, header},
};
use hyper::{body::Incoming, server::conn::http1, service::service_fn};
use regen_core::{Cancellation, Error, Result};
use std::{convert::Infallible, net::SocketAddr, sync::Arc, time::Duration};
use tokio::{net::TcpListener, task::JoinSet};

/// Routing only; all transports share the same native Host/Origin/body guards.
pub trait Responder: Clone + Send + Sync + 'static {
    fn respond(&self, method: &str, path: &str) -> Result<Response>;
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
fn wire(response: Response) -> HttpResponse<Body> {
    let mut result = HttpResponse::new(Body::from(Bytes::from_owner(response.body)));
    *result.status_mut() = axum::http::StatusCode::from_u16(response.status)
        .unwrap_or(axum::http::StatusCode::INTERNAL_SERVER_ERROR);
    let headers = result.headers_mut();
    if let Ok(value) = response.media_type.parse() {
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
    result
}
fn route<R: Responder>(
    view: &R,
    authority: &str,
    request: Request<Incoming>,
) -> HttpResponse<Body> {
    let head = request.method() == axum::http::Method::HEAD;
    let wire = |mut response: Response| {
        if head {
            response.body = Arc::from([]);
        }
        wire(response)
    };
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
    match view.respond(request.method().as_str(), request.uri().path()) {
        Ok(response) => wire(response),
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
