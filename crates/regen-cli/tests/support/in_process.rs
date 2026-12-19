// SPDX-License-Identifier: Apache-2.0
//! Use Command as an argv builder. Only the test process's own environment
//! can be shared. Changes to it require an actual child.
use std::{
    io,
    process::{Command, ExitStatus, Output},
};

pub(crate) trait InProcess {
    fn invoke(&mut self) -> io::Result<Output>;
}

impl InProcess for Command {
    fn invoke(&mut self) -> io::Result<Output> {
        if self
            .get_envs()
            .any(|(key, value)| std::env::var_os(key).as_deref() != value)
            || self.get_args().next().is_some_and(|name| {
                matches!(
                    name.to_str(),
                    Some(
                        "preview"
                            | "watch"
                            | "evidence"
                            | "source-index"
                            | "mcp"
                            | "inspect"
                            | "docs-dev"
                    )
                )
            })
        {
            return self.output();
        }
        let (code, stdout, stderr) = super::invoke(
            self.get_args().map(ToOwned::to_owned).collect(),
            self.get_current_dir(),
        );
        #[cfg(unix)]
        let status =
            <ExitStatus as std::os::unix::process::ExitStatusExt>::from_raw(i32::from(code) << 8);
        #[cfg(windows)]
        let status =
            <ExitStatus as std::os::windows::process::ExitStatusExt>::from_raw(u32::from(code));
        Ok(Output {
            status,
            stdout,
            stderr,
        })
    }
}
