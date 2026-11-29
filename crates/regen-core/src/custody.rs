// SPDX-License-Identifier: Apache-2.0
//! Explicit logical byte custody, independent of I/O and serialization.
use crate::{Error, Result};
use std::sync::{Arc, Mutex};

#[derive(Debug)]
struct State {
    used: u64,
    poisoned: bool,
}
/// One caller-selected envelope. Cloning a handle does not reserve bytes.
/// This is not a machine disk, allocator, or process-RSS limit.
#[derive(Clone, Debug)]
pub struct ByteLedger {
    maximum: u64,
    state: Arc<Mutex<State>>,
}
impl ByteLedger {
    pub fn new(maximum: u64) -> Self {
        Self {
            maximum,
            state: Arc::new(Mutex::new(State {
                used: 0,
                poisoned: false,
            })),
        }
    }
    pub fn maximum(&self) -> u64 {
        self.maximum
    }
    pub fn same_scope(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.state, &other.state)
    }
    /// Fail closed when an owner cannot bound unresolved residual custody.
    pub fn poison(&self) {
        if let Ok(mut state) = self.state.lock() {
            state.poisoned = true;
        }
    }
    pub fn retained_bytes(&self) -> Result<u64> {
        Ok(self
            .state
            .lock()
            .map_err(|_| Error::limit("poisoned byte custody"))?
            .used)
    }
    /// Reserve before an effect. A failed/partial effect retains its full attempt.
    pub fn reserve(&self, bytes: u64) -> Result<ByteLease> {
        let mut lease = ByteLease {
            ledger: self.clone(),
            bytes: 0,
        };
        lease.grow(bytes)?;
        Ok(lease)
    }
}
/// Opaque, non-cloneable, nonserializable reservation. Owners must explicitly
/// release only after confirmed removal or the documented durable handoff.
/// Losing an unresolved lease poisons all future admission to this scope.
#[derive(Debug)]
pub struct ByteLease {
    ledger: ByteLedger,
    bytes: u64,
}
impl ByteLease {
    pub fn bytes(&self) -> u64 {
        self.bytes
    }
    pub fn ledger(&self) -> &ByteLedger {
        &self.ledger
    }
    pub fn grow(&mut self, bytes: u64) -> Result<()> {
        let mut state = self
            .ledger
            .state
            .lock()
            .map_err(|_| Error::limit("poisoned byte custody"))?;
        if state.poisoned {
            return Err(Error::limit("unresolved byte custody"));
        }
        let used = state
            .used
            .checked_add(bytes)
            .ok_or_else(|| Error::limit("shared byte custody"))?;
        if used > self.ledger.maximum {
            return Err(Error::limit("shared byte custody"));
        }
        let owned = self
            .bytes
            .checked_add(bytes)
            .ok_or_else(|| Error::limit("shared byte custody"))?;
        state.used = used;
        self.bytes = owned;
        Ok(())
    }
    /// Caller attests that no transient copy covered by this lease remains, or
    /// that all bytes passed the caller's explicit durable-output boundary.
    pub fn release(mut self) {
        if let Ok(mut state) = self.ledger.state.lock() {
            state.used -= self.bytes;
            self.bytes = 0;
        }
    }
}
impl Drop for ByteLease {
    fn drop(&mut self) {
        if self.bytes != 0
            && let Ok(mut state) = self.ledger.state.lock()
        {
            state.poisoned = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shared_handles_overlap_and_explicit_release() {
        let ledger = ByteLedger::new(10);
        let shared = ledger.clone();
        let first = ledger.reserve(6).unwrap();
        assert_eq!(shared.retained_bytes().unwrap(), 6);
        assert!(shared.reserve(5).is_err());
        let second = shared.reserve(4).unwrap();
        first.release();
        assert_eq!(ledger.retained_bytes().unwrap(), 4);
        second.release();
        assert_eq!(ledger.retained_bytes().unwrap(), 0);
    }
    #[test]
    fn abandoned_partial_attempt_never_refunds_capacity() {
        let ledger = ByteLedger::new(10);
        let mut attempt = ledger.reserve(4).unwrap();
        attempt.grow(3).unwrap();
        drop(attempt);
        assert_eq!(ledger.retained_bytes().unwrap(), 7);
        assert!(ledger.reserve(1).is_err());
    }
}
