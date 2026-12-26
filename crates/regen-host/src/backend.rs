// SPDX-License-Identifier: Apache-2.0
use crate::{Limits, storage::Stored, time::Budget};
use regen_core::{Error, Result};
use regen_state::store::{Backend, Phase};
use std::sync::{Mutex, TryLockError};

#[derive(Debug)]
pub struct Failure {
    pub error: Error,
    pub phase: Option<Phase>,
    pub pending: Option<Box<crate::file::Pending>>,
}
impl From<Error> for Failure {
    fn from(error: Error) -> Self {
        Self {
            error,
            phase: None,
            pending: None,
        }
    }
}
impl Failure {
    pub fn uncertain(phase: Phase, error: Error) -> Self {
        Self {
            error,
            phase: Some(phase),
            pending: None,
        }
    }
    pub fn pending(pending: crate::file::Pending, error: Error) -> Self {
        Self {
            phase: Some(pending.phase),
            error,
            pending: Some(Box::new(pending)),
        }
    }
    pub(crate) fn matches_workspace(&self, workspace: &str) -> bool {
        self.pending.as_ref().is_none_or(|pending| {
            pending.candidate.workspace == workspace
                && pending
                    .prior
                    .as_ref()
                    .is_none_or(|head| head.workspace == workspace)
                && pending
                    .receipt
                    .as_ref()
                    .is_none_or(|receipt| receipt.expected_head.workspace == workspace)
        })
    }
    pub(crate) fn for_workspace(self, workspace: &str) -> Self {
        if self.matches_workspace(workspace) {
            self
        } else {
            Error::invalid("unauthorized", "native store workspace differs").into()
        }
    }
}
pub type BackendResult<T> = std::result::Result<T, Failure>;
/// One selected store, never a dual-write or shadow authoritative head. The callback runs while
/// the native transaction/lock is held; Some replaces the whole state/head/receipt unit.
pub trait Store: Send + Sync {
    fn kind(&self) -> Backend;
    fn transaction<T>(
        &self,
        locator: &str,
        limits: &Limits,
        budget: &Budget<'_>,
        before_install: &dyn Fn() -> Result<()>,
        f: impl FnOnce(Option<&Stored>) -> Result<(Option<Stored>, T)>,
    ) -> BackendResult<T>;
    /// Observe under the native lock. The callback must admit the exact pending
    /// request before cleanup; final native authority is rechecked at that effect.
    /// Reconciliation never invokes a model or renews mutation authority.
    fn reconcile<T>(
        &self,
        locator: &str,
        limits: &Limits,
        budget: &Budget<'_>,
        before_cleanup: &dyn Fn() -> Result<()>,
        observe: impl FnOnce(Option<&Stored>, Option<&crate::file::Pending>) -> Result<T>,
    ) -> BackendResult<T>;
    /// Explicit non-executing reconciliation under the same native lock. Memory has no
    /// partially installed transaction and therefore does not admit this recovery path.
    fn recover<T>(
        &self,
        _: &str,
        _: &Limits,
        _: &Budget<'_>,
        _: &dyn Fn() -> Result<()>,
        _: impl FnOnce(Option<&Stored>) -> Result<(Stored, T)>,
    ) -> BackendResult<T> {
        Err(Error::invalid(
            "recovery_required",
            "no native uncertain mutation to resolve",
        )
        .into())
    }
}
#[derive(Default)]
pub struct Memory {
    state: Mutex<Option<Stored>>,
}
impl std::fmt::Debug for Memory {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Memory").finish_non_exhaustive()
    }
}
impl Store for Memory {
    fn kind(&self) -> Backend {
        Backend::Memory
    }
    fn transaction<T>(
        &self,
        _: &str,
        limits: &Limits,
        budget: &Budget<'_>,
        before_install: &dyn Fn() -> Result<()>,
        f: impl FnOnce(Option<&Stored>) -> Result<(Option<Stored>, T)>,
    ) -> BackendResult<T> {
        let mut state = loop {
            budget
                .lock_check()
                .map_err(|e| Failure::uncertain(Phase::Lock, e))?;
            match self.state.try_lock() {
                Ok(g) => break g,
                Err(TryLockError::WouldBlock) => std::thread::yield_now(),
                Err(TryLockError::Poisoned(_)) => {
                    return Err(
                        Error::invalid("corrupt_state", "poisoned memory transaction").into(),
                    );
                }
            }
        };
        budget.check()?;
        let (candidate, value) = f(state.as_ref())?;
        if let Some(candidate) = candidate {
            if candidate.envelope.backend != Backend::Memory {
                return Err(
                    Error::invalid("backend_selection", "wrong memory candidate backend").into(),
                );
            }
            candidate.validate(limits, budget)?;
            crate::storage::encode_json(&candidate, limits)?;
            budget.check()?;
            before_install()?;
            budget.check()?;
            *state = Some(candidate);
        }
        Ok(value)
    }
    fn reconcile<T>(
        &self,
        locator: &str,
        limits: &Limits,
        budget: &Budget<'_>,
        _: &dyn Fn() -> Result<()>,
        observe: impl FnOnce(Option<&Stored>, Option<&crate::file::Pending>) -> Result<T>,
    ) -> BackendResult<T> {
        self.transaction(locator, limits, budget, &|| budget.check(), |current| {
            Ok((None, observe(current, None)?))
        })
    }
}
pub(crate) fn io(error: std::io::Error) -> Error {
    Error::invalid("store_io", error.to_string())
}
impl<B: Store> Store for &B {
    fn kind(&self) -> Backend {
        B::kind(self)
    }
    fn transaction<T>(
        &self,
        locator: &str,
        limits: &Limits,
        budget: &Budget<'_>,
        before_install: &dyn Fn() -> Result<()>,
        f: impl FnOnce(Option<&Stored>) -> Result<(Option<Stored>, T)>,
    ) -> BackendResult<T> {
        B::transaction(self, locator, limits, budget, before_install, f)
    }
    fn reconcile<T>(
        &self,
        locator: &str,
        limits: &Limits,
        budget: &Budget<'_>,
        before_cleanup: &dyn Fn() -> Result<()>,
        observe: impl FnOnce(Option<&Stored>, Option<&crate::file::Pending>) -> Result<T>,
    ) -> BackendResult<T> {
        B::reconcile(self, locator, limits, budget, before_cleanup, observe)
    }
    fn recover<T>(
        &self,
        locator: &str,
        limits: &Limits,
        budget: &Budget<'_>,
        before_install: &dyn Fn() -> Result<()>,
        f: impl FnOnce(Option<&Stored>) -> Result<(Stored, T)>,
    ) -> BackendResult<T> {
        B::recover(self, locator, limits, budget, before_install, f)
    }
}
