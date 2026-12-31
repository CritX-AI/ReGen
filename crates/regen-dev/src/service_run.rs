// SPDX-License-Identifier: Apache-2.0
use crate::{
    service::{Builder, Session},
    watch::Cancel,
};
use regen_core::{Cancellation, Error, Result, contracts::Disposition};
use std::{
    io::{BufRead, Write},
    net::SocketAddr,
    path::Path,
    time::Duration,
};
pub struct Development<'a> {
    pub builder: &'a mut dyn Builder,
    pub output: &'a Path,
    pub interval: Duration,
}
impl std::fmt::Debug for Development<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Development")
            .field("interval", &self.interval)
            .finish_non_exhaustive()
    }
}

fn readiness_error(error: impl std::fmt::Display) -> Error {
    Error::new(
        Disposition::ProviderError,
        "stdout",
        format!(
            "could not write service readiness: {error}; service stopped, check stdout and any generated files before retrying"
        ),
    )
}

/// Bind the existing native transport, emit exactly one readiness JSON line,
/// and own all connections until cooperative newline cancellation. EOF is inert.
pub fn run(
    session: Session,
    address: SocketAddr,
    mut development: Option<Development<'_>>,
) -> Result<()> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| Error::invalid("service_runtime", "native HTTP runtime unavailable"))?;
    let bound = runtime.block_on(crate::http::bind(crate::http::Config { address }))?;
    let address = bound.address();
    let cancellation = Cancel::default();
    let stop = cancellation.clone();
    std::thread::spawn(move || {
        // Only the first line matters: a line cancels, EOF or a read error is inert.
        if let Some(Ok(_)) = std::io::stdin().lock().lines().next() {
            stop.cancel();
        }
    });
    if let Some(dev) = development.as_mut() {
        let mut directory = std::fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            directory.mode(0o700);
        }
        directory
            .create(dev.output)
            .map_err(|e| Error::invalid("service_output", e.to_string()))?;
        std::fs::create_dir(dev.output.join("generations"))
            .map_err(|e| Error::invalid("service_output", e.to_string()))?;
        if !session.rebuild(dev.builder, dev.output, &cancellation)? {
            return Err(Error::invalid(
                "service_initial_build",
                format!(
                    "initial native documentation generation failed: {}",
                    session.status()?.diagnostic
                ),
            ));
        }
    }
    let editor_session = development
        .as_ref()
        .map(|d| d.output.join("editor-session.json"))
        .filter(|p| p.is_file());
    let ready = session.ready(address, editor_session)?;
    {
        let mut stdout = std::io::stdout().lock();
        serde_json::to_writer(&mut stdout, &ready).map_err(readiness_error)?;
        stdout
            .write_all(b"\n")
            .and_then(|()| stdout.flush())
            .map_err(readiness_error)?;
    }
    let server_session = session.clone();
    let server_stop = cancellation.clone();
    let server = std::thread::spawn(move || {
        let stop = server_stop.clone();
        let result = runtime.block_on(crate::http::serve_bound(bound, server_session, server_stop));
        stop.cancel();
        result
    });
    let result = if let Some(dev) = development {
        session.watch(dev.builder, dev.output, dev.interval, &cancellation)
    } else {
        while !cancellation.is_cancelled() {
            std::thread::sleep(Duration::from_millis(25));
        }
        Ok(())
    };
    cancellation.cancel();
    let served = server
        .join()
        .map_err(|_| Error::invalid("service_http", "native transport failed"))?;
    result?;
    served
}
