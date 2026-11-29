// SPDX-License-Identifier: Apache-2.0
//! Stable read-only chrome over the existing immutable generation routes.
use crate::Response;
use std::sync::{Arc, LazyLock};

static HTML: LazyLock<Response> = LazyLock::new(|| {
    Response::bytes(
        "text/html; charset=utf-8",
        Arc::from(include_bytes!("preview.html").as_slice()),
    )
});
static CSS: LazyLock<Response> = LazyLock::new(|| {
    Response::bytes(
        "text/css; charset=utf-8",
        Arc::from(include_bytes!("preview.css").as_slice()),
    )
});
static SCRIPT: LazyLock<Response> = LazyLock::new(|| {
    Response::bytes(
        "text/javascript; charset=utf-8",
        Arc::from(include_bytes!("preview.js").as_slice()),
    )
});

pub(crate) fn response(path: &str) -> Option<Response> {
    Some(
        match path {
            "/" => &*HTML,
            "/__regen/preview.css" => &*CSS,
            "/__regen/preview.js" => &*SCRIPT,
            _ => return None,
        }
        .clone(),
    )
}
