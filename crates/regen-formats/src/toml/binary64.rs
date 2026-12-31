// SPDX-License-Identifier: Apache-2.0
//! Exact receiver checks on decimal tokens, before any binary rounding.

const MAX_TOKEN: usize = 1200;

/// Whether a signed decimal integer or decimal with optional exponent has an
/// exact finite binary64 representation. Both signs of zero fit. Invalid tokens
/// and tokens over 1,200 bytes fail closed. Use the spelling in the forward JSON.
#[must_use]
pub fn fits_binary64(lexeme: &str) -> bool {
    classify(lexeme).is_some_and(|(fits, _)| fits)
}

// The second result distinguishes negative zero. An unexamined token has no result.
pub(super) fn classify(lexeme: &str) -> Option<(bool, bool)> {
    if lexeme.len() > MAX_TOKEN {
        return None;
    }
    let unsigned = lexeme.strip_prefix(['-', '+']).unwrap_or(lexeme);
    let (mantissa, power) = unsigned.split_once(['e', 'E']).unwrap_or((unsigned, "0"));
    let exponent = power.strip_prefix(['-', '+']).unwrap_or(power);
    if exponent.is_empty() || !exponent.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let (whole, fraction) = match mantissa.split_once('.') {
        Some((_, "")) => return None,
        Some(pair) => pair,
        None => (mantissa, ""),
    };
    if whole.is_empty()
        || !whole
            .bytes()
            .chain(fraction.bytes())
            .all(|b| b.is_ascii_digit())
    {
        return None;
    }
    if fraction.is_empty()
        && power == "0"
        && let Ok(integer) = whole.parse::<u64>()
    {
        return Some((
            integer == 0 || integer.ilog2() - integer.trailing_zeros() < 53,
            integer == 0 && lexeme.starts_with('-'),
        ));
    }
    let mut digits: Vec<_> = whole
        .bytes()
        .chain(fraction.bytes())
        .skip_while(|b| *b == b'0')
        .map(|b| b - b'0')
        .collect();
    if digits.is_empty() {
        return Some((true, lexeme.starts_with('-')));
    }
    let Ok(power) = power.parse::<i32>() else {
        return Some((false, false));
    };
    let mut e = power.saturating_sub(i32::try_from(fraction.len()).ok()?);
    while digits.last() == Some(&0) {
        digits.pop();
        e = e.saturating_add(1);
    }
    let magnitude = e.saturating_add(i32::try_from(digits.len()).ok()? - 1);
    // With no trailing decimal zeros, e < 0 requires an odd multiple of
    // 5^(-e). For e >= 0 the odd significand includes 5^e, and 5^23 > 2^53.
    if !(-324..=308).contains(&magnitude) || !(-1074..=22).contains(&e) {
        return Some((false, false));
    }
    Some((fits(&mut digits, e), false))
}

// Long division on decimal digits. Divisors are at most 2^30.
fn divide(digits: &mut [u8], divisor: u64) -> Option<u64> {
    let mut rem = 0;
    for digit in digits {
        let n = 10 * rem + u64::from(*digit);
        *digit = u8::try_from(n / divisor).ok()?;
        rem = n % divisor;
    }
    Some(rem)
}

fn fits(digits: &mut [u8], e: i32) -> bool {
    let mut k = i64::from(e);
    if e < 0 {
        let mut fives = e.unsigned_abs();
        while fives > 0 {
            let count = fives.min(12);
            if divide(digits, 5_u64.pow(count)) != Some(0) {
                return false;
            }
            fives -= count;
        }
    } else {
        while digits.last().is_some_and(|d| d.is_multiple_of(2)) {
            // The final 30 decimal digits determine divisibility by 2^30.
            let low = digits
                .iter()
                .rev()
                .take(30)
                .rev()
                .fold(0_u64, |n, d| (10 * n + u64::from(*d)) % (1 << 30));
            let shift = low.trailing_zeros().min(30);
            if divide(digits, 1 << shift) != Some(0) {
                return false;
            }
            k += i64::from(shift);
        }
    }
    let mut q = 0_u64;
    for &d in digits.iter() {
        q = q * 10 + u64::from(d);
        if q >= 1 << 53 {
            return false;
        }
    }
    for _ in 0..e {
        q *= 5;
        if q >= 1 << 53 {
            return false;
        }
    }
    // q is odd and has at most 53 bits. This also covers subnormals:
    // the lowest set bit cannot be below -1074.
    k >= -1074 && k + 63 - i64::from(q.leading_zeros()) <= 1023
}

#[cfg(test)]
mod tests {
    use super::{classify, fits_binary64};

    #[test]
    fn exact_decimal_boundaries() {
        for token in [
            "0",
            "-0.0",
            "0.125",
            "+125E-3",
            "9007199254740992",
            "1e22",
            "0.1000000000000000055511151231257827021181583404541015625",
        ] {
            assert!(fits_binary64(token), "{token}");
        }
        assert_eq!(classify("-0.00e+900"), Some((true, true)));
        for token in [
            "0.1",
            "9007199254740993",
            "9007199254740993.0",
            "-9007199254740993",
            "1e-400",
            "1e400",
            "5e-324",
            "1e23",
            "1e99999999999",
            "1e-2147483648",
            "",
            "1e",
            "-.",
            "1.",
            "1e--1",
            "NaN",
            "1.0x",
        ] {
            assert!(!fits_binary64(token), "{token}");
        }
        assert!(!fits_binary64(&"0".repeat(1201)));
    }

    #[test]
    fn finite_range_and_subnormal_spacing() {
        // Form exact powers by decimal multiplication, with no floating conversion.
        fn times_power(mut digits: Vec<u8>, factor: u8, power: usize) -> String {
            for _ in 0..power {
                let mut carry = 0;
                for d in &mut digits {
                    let value = *d * factor + carry;
                    *d = value % 10;
                    carry = value / 10;
                }
                if carry != 0 {
                    digits.push(carry);
                }
            }
            digits.iter().rev().map(|d| char::from(b'0' + d)).collect()
        }
        let minimum = times_power(vec![1], 5, 1074);
        assert!(fits_binary64(&format!("{minimum}e-1074")));
        assert!(fits_binary64(&format!(
            "{}e-1074",
            times_power(vec![3], 5, 1074)
        )));
        assert!(!fits_binary64(&format!(
            "{}e-1075",
            times_power(vec![3], 5, 1075)
        )));
        let max_significand = "9007199254740991".bytes().rev().map(|b| b - b'0').collect();
        assert!(fits_binary64(&times_power(max_significand, 2, 971)));
        assert!(!fits_binary64(&times_power(vec![1], 2, 1024)));
    }
}
