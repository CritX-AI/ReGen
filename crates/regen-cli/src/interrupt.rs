// SPDX-License-Identifier: Apache-2.0
//! One process handler; each command observes only interrupts since it started.
use crate::{Error, Result};
use regen_core::Cancellation;
use std::sync::{
    LazyLock,
    atomic::{AtomicU64, Ordering},
};

static INTERRUPTS: AtomicU64 = AtomicU64::new(0);
static HANDLER: LazyLock<std::result::Result<(), ctrlc::Error>> = LazyLock::new(|| {
    ctrlc::set_handler(|| {
        INTERRUPTS.fetch_add(1, Ordering::Relaxed);
    })
});

#[derive(Debug)]
pub(crate) struct Command(u64);

impl Cancellation for Command {
    fn is_cancelled(&self) -> bool {
        INTERRUPTS.load(Ordering::Relaxed) != self.0
    }
}

pub(crate) fn command() -> Result<Command> {
    let since = INTERRUPTS.load(Ordering::Relaxed);
    HANDLER
        .as_ref()
        .map_err(|error| Error::invalid("interrupt_handler", error.to_string()))?;
    Ok(Command(since))
}
