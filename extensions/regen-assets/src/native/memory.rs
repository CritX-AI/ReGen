// SPDX-License-Identifier: Apache-2.0
use super::*;
use std::{cell::Cell, io::Write, mem::size_of};

/// Counts requested Rust payload storage, not allocator headers or process RSS.
/// Reservations are cumulative, including discarded buffers and moving-realloc
/// destinations. No allowance is returned until the entire invocation ends.
pub(super) struct Retention {
    remaining: Cell<u64>,
}
impl Retention {
    pub(super) fn new(maximum: u64) -> Self {
        Self {
            remaining: Cell::new(maximum),
        }
    }
    pub(super) fn remaining(&self) -> u64 {
        self.remaining.get()
    }
    pub(super) fn admit(&self, bytes: u64) -> Result<()> {
        let left = self
            .remaining
            .get()
            .checked_sub(bytes)
            .ok_or_else(|| Error::limit("native invocation retained memory"))?;
        self.remaining.set(left);
        Ok(())
    }
    pub(super) fn vector<T>(&self, values: &mut Vec<T>, additional: usize) -> Result<()> {
        let length = values
            .len()
            .checked_add(additional)
            .ok_or_else(|| Error::limit("native retained vector length"))?;
        if length > values.capacity() {
            self.admit(
                length
                    .checked_mul(size_of::<T>())
                    .ok_or_else(|| Error::limit("native retained vector bytes"))?
                    as u64,
            )?;
            values
                .try_reserve_exact(additional)
                .map_err(|_| Error::limit("native retained vector allocation"))?;
        }
        Ok(())
    }
    pub(super) fn string(&self, value: &str) -> Result<String> {
        self.admit(value.len() as u64)?;
        let mut result = String::new();
        result
            .try_reserve_exact(value.len())
            .map_err(|_| Error::limit("native retained string allocation"))?;
        result.push_str(value);
        Ok(result)
    }
}
struct Counter {
    length: u64,
    maximum: u64,
}
impl Write for Counter {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.length = self
            .length
            .checked_add(bytes.len() as u64)
            .filter(|n| *n <= self.maximum)
            .ok_or_else(|| std::io::Error::other("native serialized buffer limit"))?;
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
pub(super) fn serialized(
    value: &impl Serialize,
    maximum: u64,
    cancel: &dyn Cancellation,
    budget: Option<&Retention>,
) -> Result<Vec<u8>> {
    struct Writer<'a, W> {
        output: W,
        cancel: &'a dyn Cancellation,
    }
    impl<W: Write> Write for Writer<'_, W> {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            if self.cancel.is_cancelled() {
                return Err(std::io::Error::other("native serialization cancelled"));
            }
            self.output.write(bytes)
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let failure = || {
        if cancel.is_cancelled() {
            Error::new(
                Disposition::Cancelled,
                "native_serialization",
                "native serialization cancelled",
            )
        } else {
            Error::limit("native serialized buffer")
        }
    };
    let mut count = Writer {
        output: Counter { length: 0, maximum },
        cancel,
    };
    serde_json::to_writer(&mut count, value).map_err(|_| failure())?;
    let length = count.output.length;
    if let Some(budget) = budget {
        budget.admit(length)?;
    }
    let length =
        usize::try_from(length).map_err(|_| Error::limit("native serialized platform length"))?;
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(length)
        .map_err(|_| Error::limit("native serialized allocation"))?;
    // The immutable Serialize inputs are traversed twice; the second pass may
    // not grow the vector even if a future serializer accidentally differs.
    struct Exact<'a> {
        bytes: &'a mut Vec<u8>,
        length: usize,
    }
    impl Write for Exact<'_> {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            if bytes.len() > self.length - self.bytes.len() {
                return Err(std::io::Error::other("native serialization count differs"));
            }
            self.bytes.extend_from_slice(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    serde_json::to_writer(
        &mut Writer {
            output: Exact {
                bytes: &mut bytes,
                length,
            },
            cancel,
        },
        value,
    )
    .map_err(|_| failure())?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Never;
    impl Cancellation for Never {
        fn is_cancelled(&self) -> bool {
            false
        }
    }
    #[test]
    fn serialization_reserves_escaped_bytes_before_allocation() {
        let value = "\n\"\\😀";
        let bytes = serde_json::to_vec(value).unwrap();
        let budget = Retention::new(bytes.len() as u64 - 1);
        assert_eq!(
            serialized(&value, u64::MAX, &Never, Some(&budget))
                .unwrap_err()
                .disposition,
            Disposition::LimitExceeded
        );
        assert_eq!(budget.remaining(), bytes.len() as u64 - 1);
        let budget = Retention::new(bytes.len() as u64);
        assert_eq!(
            serialized(&value, u64::MAX, &Never, Some(&budget)).unwrap(),
            bytes
        );
        assert_eq!(budget.remaining(), 0);
    }
    #[test]
    fn vector_growth_charges_old_and_new_destinations() {
        let budget = Retention::new(3 * size_of::<u64>() as u64);
        let mut values = Vec::new();
        budget.vector(&mut values, 1).unwrap();
        values.push(1u64);
        budget.vector(&mut values, 1).unwrap();
        values.push(2);
        assert_eq!(budget.remaining(), 0);
        assert_eq!(
            budget.vector(&mut values, 1).unwrap_err().disposition,
            Disposition::LimitExceeded
        );
        assert_eq!(values, [1, 2]);
    }
}
