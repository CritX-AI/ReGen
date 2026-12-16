// SPDX-License-Identifier: Apache-2.0
use regen_core::{Error, Result, StreamHasher};
use std::{cell::RefCell, sync::mpsc::sync_channel, thread};

const BLOCK: usize = 512 * 1024;
thread_local! {
    // At most three blocks (1.5 MiB) are kept per thread between files, so that
    // a run of small files does not fault in fresh memory for each one.
    static BLOCKS: RefCell<Vec<Vec<u8>>> = const { RefCell::new(Vec::new()) };
}
fn block() -> Vec<u8> {
    BLOCKS
        .with_borrow_mut(Vec::pop)
        .unwrap_or_else(|| vec![0; BLOCK])
}
fn keep(block: Vec<u8>) {
    BLOCKS.with_borrow_mut(|blocks| {
        if blocks.len() < 3 && block.capacity() >= BLOCK {
            blocks.push(block);
        }
    });
}

pub(super) fn serial(
    buffer: &mut [u8],
    next: &mut impl FnMut(&mut [u8]) -> Result<usize>,
) -> Result<String> {
    let mut hash = StreamHasher::new();
    loop {
        let n = next(buffer)?;
        if n == 0 {
            return Ok(hash.finish());
        }
        let bytes = buffer
            .get(..n)
            .ok_or_else(|| Error::invalid("copy_stage", "invalid read count"))?;
        #[cfg(test)]
        let start = std::time::Instant::now();
        hash.update(bytes);
        #[cfg(test)]
        {
            super::meter::hashed(n as u64);
            super::meter::HASH_TIME.set(super::meter::HASH_TIME.get() + start.elapsed());
        }
    }
}

struct Digested {
    digest: String,
    #[cfg(test)]
    bytes: u64,
    #[cfg(test)]
    time: std::time::Duration,
}

/// Transfer and hash concurrently. Buffers circulate in byte order (three, or
/// eight from 64 MiB on, 4 MiB, so that a slow read or hash does not stall the
/// other side); only the calling thread owns the files and cancellation
/// callback. A file of `length` moves in 32 parts of at least 32 KiB and at
/// most 512 KiB, so that a small file also overlaps most of its reading with
/// its hashing.
pub(super) fn large(
    buffer: &mut [u8],
    next: &mut impl FnMut(&mut [u8]) -> Result<usize>,
    length: u64,
) -> Result<String> {
    let size = usize::try_from(length / 32).map_or(BLOCK, |n| n.clamp(32 * 1024, BLOCK));
    let depth = if length >= 64 * 1024 * 1024 { 8 } else { 3 };
    thread::scope(|scope| {
        let (jobs, work) = sync_channel::<Vec<u8>>(depth - 1);
        let (free, pool) = sync_channel(depth);
        // The spare blocks wait in the pool before the worker starts, so the
        // first reads never wait for the thread to come up.
        for spare in std::iter::repeat_with(block).take(depth - 1) {
            free.send(spare).map_err(|e| {
                Error::invalid("copy_stage", format!("hash buffer unavailable: {e}"))
            })?;
        }
        let worker = thread::Builder::new().spawn_scoped(scope, move || {
            let mut hash = StreamHasher::new();
            #[cfg(test)]
            let (mut bytes, mut time) = (0, std::time::Duration::ZERO);
            for block in work {
                #[cfg(test)]
                let start = std::time::Instant::now();
                hash.update(&block);
                #[cfg(test)]
                {
                    bytes += block.len() as u64;
                    time += start.elapsed();
                }
                if free.send(block).is_err() {
                    break;
                }
            }
            Digested {
                digest: hash.finish(),
                #[cfg(test)]
                bytes,
                #[cfg(test)]
                time,
            }
        });
        let Ok(worker) = worker else {
            return serial(buffer, next);
        };
        let mut block = block();
        loop {
            block.resize(size, 0);
            let n = next(&mut block)?;
            if n == 0 {
                break;
            }
            block.truncate(n);
            jobs.send(block).map_err(|e| {
                Error::invalid("copy_stage", format!("hash worker unavailable: {e}"))
            })?;
            block = pool.recv().map_err(|e| {
                Error::invalid("copy_stage", format!("hash buffer unavailable: {e}"))
            })?;
        }
        drop(jobs);
        let result = worker.join().map_err(|_panic| {
            Error::invalid("copy_stage", "hash worker stopped without a digest")
        })?;
        keep(block);
        while let Ok(block) = pool.try_recv() {
            keep(block);
        }
        #[cfg(test)]
        {
            super::meter::hashed(result.bytes);
            super::meter::HASH_TIME.set(super::meter::HASH_TIME.get() + result.time);
        }
        Ok(result.digest)
    })
}
