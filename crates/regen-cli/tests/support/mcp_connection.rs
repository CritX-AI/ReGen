// SPDX-License-Identifier: Apache-2.0
//! Drive the same line protocol over a pair of pipes. A real child is needed
//! for tests that select process state or exercise the stdio boundary.
use std::{
    io::{self, BufReader, PipeReader, PipeWriter, Read},
    path::Path,
    process::{Child, Command},
    thread::{self, JoinHandle},
};

pub(crate) struct Connection {
    pub(crate) input: Option<PipeWriter>,
    pub(crate) output: BufReader<PipeReader>,
    server: Option<Server>,
}
enum Server {
    Local(JoinHandle<u8>),
    Child(Child),
}
impl Connection {
    pub(crate) fn open(root: Option<&Path>, clear_evidence: bool) -> io::Result<Self> {
        if clear_evidence && std::env::var_os("REGEN_EVIDENCE").is_some() {
            let mut command = Command::new(super::binary());
            command.arg("mcp").env_remove("REGEN_EVIDENCE");
            if let Some(root) = root {
                command.arg("--root").arg(root);
            }
            return Self::child(&mut command);
        }
        let root = root
            .map(regen_build::host::HostRoot::authorize)
            .transpose()
            .map_err(|error| io::Error::other(error.message))?;
        Self::connect(|input, output| {
            Ok(Server::Local(thread::spawn(move || {
                super::serve(root, input, output)
            })))
        })
    }

    pub(crate) fn child(command: &mut Command) -> io::Result<Self> {
        Self::connect(|input, output| {
            command
                .stdin(input)
                .stdout(output)
                .spawn()
                .map(Server::Child)
        })
    }

    fn connect(
        start: impl FnOnce(PipeReader, PipeWriter) -> io::Result<Server>,
    ) -> io::Result<Self> {
        let (reader, input) = io::pipe()?;
        let (output, writer) = io::pipe()?;
        let server = start(reader, writer)?;
        Ok(Self {
            input: Some(input),
            output: BufReader::new(output),
            server: Some(server),
        })
    }

    pub(crate) fn finish(&mut self) -> io::Result<String> {
        drop(self.input.take());
        let mut rest = String::new();
        let read = self.output.read_to_string(&mut rest);
        let success = match self.server.take() {
            Some(Server::Local(worker)) => matches!(worker.join(), Ok(0)),
            Some(Server::Child(mut child)) => child.wait()?.success(),
            None => true,
        };
        read?;
        if !success {
            return Err(io::Error::other("MCP server failed"));
        }
        Ok(rest)
    }
}
impl Drop for Connection {
    fn drop(&mut self) {
        if self.server.is_some() {
            let _ = self.finish();
        }
    }
}
