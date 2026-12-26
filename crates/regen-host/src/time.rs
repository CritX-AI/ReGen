// SPDX-License-Identifier: Apache-2.0
use regen_core::{Cancellation, Error, Result};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Wall seconds are for frozen UTC timestamps; monotonic milliseconds bound work.
/// The caller must invalidate its generation on clock discontinuity/resume uncertainty.
pub trait Clock: Send + Sync {
    fn wall_seconds(&self) -> Result<u64>;
    fn monotonic_ms(&self) -> u64;
}
#[derive(Debug)]
pub struct SystemClock {
    start: Instant,
}
impl Default for SystemClock {
    fn default() -> Self {
        Self {
            start: Instant::now(),
        }
    }
}
impl Clock for SystemClock {
    fn wall_seconds(&self) -> Result<u64> {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|v| v.as_secs())
            .map_err(|_| Error::invalid("clock", "wall clock precedes epoch"))
    }
    fn monotonic_ms(&self) -> u64 {
        self.start.elapsed().as_millis().min(u64::MAX as u128) as u64
    }
}
pub struct Budget<'a> {
    pub clock: &'a dyn Clock,
    pub cancel: &'a dyn Cancellation,
    deadline: u64,
    lock_deadline: u64,
}
impl std::fmt::Debug for Budget<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Budget")
            .field("deadline", &self.deadline)
            .field("lock_deadline", &self.lock_deadline)
            .finish_non_exhaustive()
    }
}
impl<'a> Budget<'a> {
    pub fn new(
        clock: &'a dyn Clock,
        cancel: &'a dyn Cancellation,
        transaction_ms: u64,
        lock_ms: u64,
    ) -> Result<Self> {
        let start = clock.monotonic_ms();
        Ok(Self {
            clock,
            cancel,
            deadline: start
                .checked_add(transaction_ms)
                .ok_or_else(|| Error::limit("deadline"))?,
            lock_deadline: start
                .checked_add(lock_ms.min(transaction_ms))
                .ok_or_else(|| Error::limit("lock deadline"))?,
        })
    }
    pub fn check(&self) -> Result<()> {
        if self.cancel.is_cancelled() {
            return Err(Error::new(
                regen_core::contracts::Disposition::Cancelled,
                "cancelled",
                "transaction cancelled",
            ));
        }
        if self.clock.monotonic_ms() >= self.deadline {
            return Err(Error::limit("transaction deadline"));
        }
        Ok(())
    }
    pub fn lock_check(&self) -> Result<()> {
        self.check()?;
        if self.clock.monotonic_ms() >= self.lock_deadline {
            return Err(Error::limit("lock wait"));
        }
        Ok(())
    }
    pub fn remaining(&self) -> Result<Duration> {
        self.check()?;
        Ok(Duration::from_millis(
            self.deadline.saturating_sub(self.clock.monotonic_ms()),
        ))
    }
    pub fn lock_remaining(&self) -> Result<Duration> {
        self.check()?;
        Ok(Duration::from_millis(
            self.lock_deadline.saturating_sub(self.clock.monotonic_ms()),
        ))
    }
}
impl Cancellation for Budget<'_> {
    fn is_cancelled(&self) -> bool {
        self.cancel.is_cancelled() || self.clock.monotonic_ms() >= self.deadline
    }
}
/// Exact frozen UTC second format (no fractions, offsets, leap-second coercion or float time).
pub fn timestamp(seconds: u64) -> Result<String> {
    let days = seconds / 86400;
    if days > 2_932_896 {
        return Err(Error::limit("timestamp year"));
    }
    let z = days as i64 + 719468;
    let era = z / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let mut y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    y += i64::from(m <= 2);
    if y > 9999 {
        return Err(Error::limit("timestamp year"));
    }
    let t = seconds % 86400;
    Ok(format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        t / 3600,
        (t / 60) % 60,
        t % 60
    ))
}
pub fn seconds(s: &str) -> Result<u64> {
    let b = s.as_bytes();
    if b.len() != 20
        || b[4] != b'-'
        || b[7] != b'-'
        || b[10] != b'T'
        || b[13] != b':'
        || b[16] != b':'
        || b[19] != b'Z'
    {
        return Err(Error::invalid("timestamp", "expected UTC seconds"));
    }
    let n = |a: usize, z: usize| -> Result<u64> {
        if !b[a..z].iter().all(u8::is_ascii_digit) {
            return Err(Error::invalid("timestamp", "nondecimal timestamp"));
        }
        s[a..z]
            .parse()
            .map_err(|_| Error::invalid("timestamp", "invalid timestamp"))
    };
    let year = n(0, 4)?;
    let month = n(5, 7)?;
    let day = n(8, 10)?;
    let hour = n(11, 13)?;
    let minute = n(14, 16)?;
    let second = n(17, 19)?;
    if year < 1970
        || !(1..=12).contains(&month)
        || !(1..=31).contains(&day)
        || hour > 23
        || minute > 59
        || second > 59
    {
        return Err(Error::invalid("timestamp", "timestamp range"));
    }
    let y = year as i64 - i64::from(month <= 2);
    let era = y / 400;
    let yoe = y - era * 400;
    let mp = month as i64 + if month > 2 { -3 } else { 9 };
    let doy = (153 * mp + 2) / 5 + day as i64 - 1;
    let days = era * 146097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719468;
    if days < 0 {
        return Err(Error::invalid("timestamp", "timestamp before epoch"));
    }
    let value = days as u64 * 86400 + hour * 3600 + minute * 60 + second;
    if timestamp(value)? != s {
        return Err(Error::invalid("timestamp", "invalid calendar date"));
    }
    Ok(value)
}
