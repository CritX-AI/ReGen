// SPDX-License-Identifier: Apache-2.0
//! Host ABI only. Model logic lives in example.rs and is identical on both targets.
use crate::{
    bundle::{self, Status},
    wire,
};
use std::alloc::{Layout, alloc_zeroed, dealloc};
const ALIGN: usize = 8;
const OWNED_LIMIT: usize = crate::capacity::COMPILED.owned_bytes();
#[derive(Clone, Copy)]
struct Allocation {
    ptr: usize,
    len: usize,
}
thread_local! {
    static ALLOCATIONS: std::cell::RefCell<[Allocation; 64]> = const { std::cell::RefCell::new([Allocation { ptr: 0, len: 0 }; 64]) };
    static OWNED_BYTES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static BUSY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
#[expect(
    unsafe_code,
    reason = "J-INTERFACE: named export of the import-free linear-memory ABI"
)]
#[unsafe(no_mangle)]
pub extern "C" fn regen_abi_version() -> i32 {
    65536
}
#[expect(
    unsafe_code,
    reason = "J-INTERFACE: named export of the import-free linear-memory ABI"
)]
#[unsafe(no_mangle)]
pub extern "C" fn regen_alloc(len: i32) -> i32 {
    if len <= 0 || len as usize > crate::capacity::COMPILED.bundle_bytes() {
        return 0;
    }
    ALLOCATIONS.with_borrow_mut(|slots| {
        if BUSY.get()
            || OWNED_BYTES
                .get()
                .checked_add(len as usize)
                .is_none_or(|n| n > OWNED_LIMIT)
        {
            return 0;
        }
        let Some(slot) = slots.iter_mut().find(|slot| slot.ptr == 0) else {
            return 0;
        };
        let Ok(layout) = Layout::from_size_align(len as usize, ALIGN) else {
            return 0;
        };
        // SAFETY: layout has a positive size and valid alignment; free uses the same layout.
        let ptr = unsafe { alloc_zeroed(layout) } as usize;
        if ptr != 0 {
            *slot = Allocation {
                ptr,
                len: len as usize,
            };
            OWNED_BYTES.set(OWNED_BYTES.get() + len as usize);
        }
        ptr as i32
    })
}
#[expect(
    unsafe_code,
    reason = "J-INTERFACE: named export of the import-free linear-memory ABI"
)]
#[unsafe(no_mangle)]
pub extern "C" fn regen_free(ptr: i32, len: i32) {
    if BUSY.get() || ptr == 0 || len <= 0 {
        core::arch::wasm32::unreachable();
    }
    ALLOCATIONS.with_borrow_mut(|slots| {
        let slot = slots
            .iter_mut()
            .find(|a| a.ptr == ptr as u32 as usize && a.len == len as usize)
            .unwrap_or_else(|| core::arch::wasm32::unreachable());
        let layout = Layout::from_size_align(slot.len, ALIGN)
            .unwrap_or_else(|_| core::arch::wasm32::unreachable());
        // SAFETY: ptr and layout match an outstanding allocation; remove it before returning to the host.
        unsafe {
            dealloc(slot.ptr as *mut u8, layout);
        }
        *slot = Allocation { ptr: 0, len: 0 };
        OWNED_BYTES.set(OWNED_BYTES.get() - len as usize);
    });
}
fn owned(ptr: usize, len: usize) -> bool {
    if ptr == 0 || len == 0 || len > crate::capacity::COMPILED.bundle_bytes() {
        return false;
    }
    let memory = core::arch::wasm32::memory_size::<0>() * 65536;
    if ptr.checked_add(len).is_none_or(|end| end > memory) {
        return false;
    }
    ALLOCATIONS.with_borrow(|slots| {
        slots.iter().any(|a| {
            a.ptr != 0
                && a.ptr <= ptr
                && ptr
                    .checked_add(len)
                    .zip(a.ptr.checked_add(a.len))
                    .is_some_and(|(end, limit)| end <= limit)
        })
    })
}
fn disjoint(a: usize, an: usize, b: usize, bn: usize) -> bool {
    a.checked_add(an).is_some_and(|end| end <= b) || b.checked_add(bn).is_some_and(|end| end <= a)
}
#[expect(
    unsafe_code,
    reason = "J-INTERFACE: named export of the import-free linear-memory ABI"
)]
#[unsafe(no_mangle)]
pub extern "C" fn regen_call(
    op: i32,
    input_ptr: i32,
    input_len: i32,
    output_ptr: i32,
    output_cap: i32,
    result_ptr: i32,
) -> i32 {
    let ip = input_ptr as u32 as usize;
    let out = output_ptr as u32 as usize;
    let rp = result_ptr as u32 as usize;
    if input_len <= 0 || output_cap < 0 {
        return Status::InvalidInput as i32;
    }
    let il = input_len as usize;
    let cap = output_cap as usize;
    if !owned(ip, il)
        || !(if cap == 0 { out == 0 } else { owned(out, cap) })
        || !owned(rp, 8)
        || !disjoint(ip, il, out, cap)
        || !disjoint(ip, il, rp, 8)
        || !disjoint(out, cap, rp, 8)
    {
        return Status::InvalidInput as i32;
    }
    // SAFETY: owned() checked all three ranges in live allocations, and they are pairwise disjoint.
    unsafe {
        if BUSY.get() {
            return Status::InvalidInput as i32;
        }
        BUSY.set(true);
        // This area is disjoint from every input/output allocation and checked before access.
        std::ptr::write_unaligned(rp as *mut u32, 0u32.to_le());
        std::ptr::write_unaligned((rp + 4) as *mut u32, 0u32.to_le());
        let input = std::slice::from_raw_parts(ip as *const u8, il);
        let evaluated = (|| {
            let frame = bundle::decode_with_profile(input, crate::capacity::COMPILED)?;
            let call = wire::decode_call(frame.metadata)?;
            let expected_op = match call.operation {
                crate::contracts::ModelCallOperation::Validate => 1,
                crate::contracts::ModelCallOperation::Reduce => 2,
                crate::contracts::ModelCallOperation::Project => 3,
                crate::contracts::ModelCallOperation::Snapshot => 4,
                crate::contracts::ModelCallOperation::ClassifyChange => 5,
            };
            if !(1..=5).contains(&op) {
                return Err(regen_core::Error::new(
                    crate::contracts::Disposition::Unsupported,
                    "opcode",
                    "unsupported operation",
                ));
            }
            if op != expected_op {
                return Err(regen_core::Error::invalid(
                    "opcode",
                    "opcode/metadata disagreement",
                ));
            }
            // This identity is a HOST ASSERTION. The JS host compares it to its independently
            // admitted manifest and actual module bytes before calling. No self-hash is claimed.
            bundle::evaluate_frame(frame, call, crate::capacity::COMPILED)
        })();
        let status = match evaluated {
            Ok(bytes) => {
                std::ptr::write_unaligned((rp + 4) as *mut u32, (bytes.len() as u32).to_le());
                if bytes.len() > cap {
                    Status::OutputCapacity
                } else {
                    std::ptr::copy_nonoverlapping(bytes.as_ptr(), out as *mut u8, bytes.len());
                    std::ptr::write_unaligned(rp as *mut u32, (bytes.len() as u32).to_le());
                    Status::Ok
                }
            }
            Err(error) => bundle::status(&error),
        };
        BUSY.set(false);
        status as i32
    }
}

#[cfg(test)]
#[test]
fn invalid_call_releases_its_linear_memory_buffers() {
    let input = regen_alloc(1);
    let result = regen_alloc(8);
    assert_ne!(input, 0);
    assert_ne!(result, 0);
    assert_eq!(
        regen_call(1, input, 1, 0, 0, result),
        Status::InvalidInput as i32
    );
    regen_free(result, 8);
    regen_free(input, 1);
    assert!(!owned(input as u32 as usize, 1));
}

#[cfg(test)]
#[test]
fn freeing_a_buffer_returns_its_capacity() {
    let initial = OWNED_BYTES.get();
    let ptr = regen_alloc(8);
    assert_ne!(ptr, 0);
    assert_eq!(OWNED_BYTES.get(), initial + 8);
    regen_free(ptr, 8);
    assert_eq!(OWNED_BYTES.get(), initial);
}
