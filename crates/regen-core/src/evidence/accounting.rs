// SPDX-License-Identifier: Apache-2.0
//! Exact counts for summaries and element traces. A link counts toward
//! coverage even when its value changed. Restoration compares the artifacts.
use super::{MAX_COUNT, Outcomes};

impl Outcomes {
    pub(super) fn denominator(self) -> Option<u64> {
        [
            self.consumed,
            self.excluded,
            self.failed,
            self.mapped,
            self.passthrough,
            self.unknown,
        ]
        .into_iter()
        .try_fold(0u64, u64::checked_add)
        .filter(|&n| n <= MAX_COUNT)
    }
}

/// Partition the source population into measured and outside units.
/// Each measured unit either has a link or ends at this step.
#[must_use]
pub fn measured_scope(total: u64, carried: u64, ended: u64) -> Option<(u64, u64)> {
    let measured = carried.checked_add(ended)?;
    Some((measured, total.checked_sub(measured)?))
}

/// Strongest observed round-trip relation for the selected source.
/// A successful profile comparison alone can only establish value equality.
#[must_use]
pub fn restoration_grade(source: &[u8], back: &[u8], equal_values: bool) -> &'static str {
    if source == back {
        "bytes"
    } else if equal_values {
        "values"
    } else {
        "none"
    }
}

#[test]
fn last_exact_count_includes_excluded_and_unknown_units() {
    let counts = Outcomes {
        mapped: MAX_COUNT - 2,
        excluded: 1,
        unknown: 1,
        ..Outcomes::default()
    };
    assert_eq!(counts.denominator(), Some(MAX_COUNT));
    let excess = Outcomes {
        failed: 1,
        ..counts
    };
    assert_eq!(excess.denominator(), None);
    let overflow = Outcomes {
        mapped: u64::MAX,
        ..counts
    };
    assert_eq!(overflow.denominator(), None);
}

#[test]
fn trace_partition_refuses_the_first_excess_unit_even_at_full_width() {
    assert_eq!(measured_scope(0, 0, 0), Some((0, 0)));
    assert_eq!(measured_scope(4, 2, 1), Some((3, 1)));
    assert_eq!(measured_scope(4, 2, 3), None);
    assert_eq!(
        measured_scope(u64::MAX, u64::MAX - 1, 1),
        Some((u64::MAX, 0))
    );
    assert_eq!(measured_scope(u64::MAX, u64::MAX - 1, 2), None);
}

#[cfg(kani)]
mod proofs {
    use super::*;

    #[kani::proof]
    #[kani::unwind(7)]
    fn summary_conserves_dispositions() {
        let o = Outcomes {
            consumed: kani::any(),
            excluded: kani::any(),
            failed: kani::any(),
            mapped: kani::any(),
            passthrough: kani::any(),
            unknown: kani::any(),
        };
        let carried = u128::from(o.mapped) + u128::from(o.passthrough);
        let other = u128::from(o.consumed)
            + u128::from(o.excluded)
            + u128::from(o.failed)
            + u128::from(o.unknown);
        let exact = carried + other;
        let result = o.denominator();
        assert!(result.map(u128::from) == (exact <= u128::from(MAX_COUNT)).then_some(exact));
        if let Some(total) = result {
            // Shares are exact numerator/denominator pairs. Zero is not applicable.
            assert!(
                (total != 0 && o.mapped + o.passthrough == total) == (carried != 0 && other == 0)
            );
            kani::cover!(
                total == MAX_COUNT && o.excluded > 0,
                "last exact summary with exclusions"
            );
            kani::cover!(total == 0, "empty population");
        }
        kani::cover!(exact > u128::from(u64::MAX), "overflow refused");
    }

    #[kani::proof]
    #[kani::unwind(1)]
    fn trace_conserves_population() {
        let (total, carried, ended) = (kani::any(), kani::any(), kani::any());
        let scope = measured_scope(total, carried, ended);
        let sum = u128::from(carried) + u128::from(ended);
        assert!(scope.is_some() == (sum <= u128::from(total)));
        if let Some((measured, outside)) = scope {
            assert!(measured + outside == total);
            assert!(carried + ended == measured);
            assert!((carried == total) == (ended == 0 && outside == 0));
            kani::cover!(ended > 0 && outside > 0 && carried > 0, "partial coverage");
        }
        kani::cover!(sum > u128::from(u64::MAX), "overlapping counts refused");
    }

    #[kani::proof]
    #[kani::unwind(9)]
    fn byte_grade_requires_every_byte() {
        let a: [u8; 8] = kani::any();
        let b: [u8; 8] = kani::any();
        let (n, m): (usize, usize) = (kani::any(), kani::any());
        kani::assume(n <= a.len() && m <= b.len());
        let values = kani::any();
        // J-TEST: both arrays have eight bytes. The assumptions bound
        // both prefixes and every index used by the independent comparison.
        let grade = restoration_grade(&a[..n], &b[..m], values);
        let mut same = n == m;
        for i in 0..n {
            same &= a[i] == b[i];
        }
        assert!((grade == "bytes") == same);
        assert!((grade == "values") == (!same && values));
        assert!((grade == "none") == (!same && !values));
        kani::cover!(n == 8 && same, "full reconstruction");
        kani::cover!(n == m && !same && values, "different spelling");
        kani::cover!(n > m && !values, "missing bytes");
    }
}
