// SPDX-License-Identifier: Apache-2.0
//! Bounded byte proofs, before UTF-8 conversion. The full readers and
//! their resource and diagnostic paths are exercised in tests/csv.rs.
use super::*;

const TAB: u8 = b'\t';

fn prefix<const N: usize>(data: &[u8; N]) -> &[u8] {
    let len: usize = kani::any();
    kani::assume(len <= N);
    // J-TEST: the symbolic prefix length is bounded by the backing array.
    &data[..len]
}

#[kani::proof]
#[kani::unwind(5)]
fn tsv_cell_admission() {
    let data: [u8; 4] = kani::any();
    let text = prefix(&data);
    let mut nul = false;
    let mut reserved = false;
    for &byte in text {
        nul |= byte == 0;
        reserved |= matches!(byte, b'\t' | b'\r' | b'\n' | b'"');
    }
    let valid = validate(text);
    assert!((valid == Err(Fault::Nul)) == nul);
    assert!(valid.is_ok() == !nul);
    let bare = valid.is_ok() && !needs_quotes(text, TAB);
    assert!(!bare || (!nul && !reserved && !text.is_empty()));
    kani::cover!(nul, "NUL refused");
    kani::cover!(reserved && !nul && !bare, "quoted control");
    kani::cover!(bare && text.contains(&b','), "comma stays bare");

    let size: usize = kani::any();
    assert!(field_fits(size) == (size <= 1_048_576));
    kani::cover!(
        !field_fits(size) && size == 1_048_577,
        "first excess decoded byte"
    );
}

#[kani::proof]
#[kani::unwind(4)]
fn tsv_table_admission() {
    let a: [u8; 3] = kani::any();
    let b: [u8; 3] = kani::any();
    let (a, b) = (prefix(&a), prefix(&b));
    // Membership is over decoded bytes. Model insertion into an empty
    // set and then into the singleton containing the first column.
    let first = header_name(a.is_empty(), || Ok::<_, ()>(true));
    let second = header_name(b.is_empty(), || Ok::<_, ()>(b != a));
    let names = first == Ok(Name::New) && second == Ok(Name::New);
    assert!(names == (!a.is_empty() && !b.is_empty() && a != b));
    kani::cover!(second == Ok(Name::Duplicate), "duplicate decoded name");
    kani::cover!(first == Ok(Name::Empty), "empty header");
    let (width, fields): (usize, usize) = (kani::any(), kani::any());
    let accepted = rectangular(width, fields);
    assert!(accepted == (width == fields && width > 0 && fields <= 4096));
    kani::cover!(names && accepted && width == 2, "two distinct columns");
    kani::cover!(names && !accepted && fields < width, "short record");
    kani::cover!(names && !accepted && fields > width, "long record");
    kani::cover!(
        !accepted && fields == 4097 && width == fields,
        "column limit"
    );
}

// J-TEST: each of four fields needs at most four bytes plus a separator.
// Direct writes and the final prefix slice make Kani check this bound.
struct Wire {
    data: [u8; 20],
    len: usize,
}

impl Wire {
    fn append(&mut self, part: &[u8]) -> Result<(), ()> {
        for &byte in part {
            self.data[self.len] = byte;
            self.len += 1;
        }
        Ok(())
    }

    fn field(&mut self, text: &[u8], column: usize) {
        let cell = validate(text);
        assert!(cell.is_ok());
        if let Ok(cell) = cell {
            assert!(emit(cell, column, TAB, |part| self.append(part)).is_ok());
        }
    }
}

// Read the field boundary with the production scanner. Independently
// undo quote doubling and compare the entire decoded field in order.
fn readback(wire: &[u8], at: &mut usize, expected: &[u8], separator: u8) {
    let quoted = wire.get(*at) == Some(&b'"');
    *at += usize::from(quoted);
    let mut raw = *at;
    let escaped = scan(wire, at, TAB, quoted, || false);
    assert!(escaped == Ok(expected.contains(&b'"')));
    for &byte in expected {
        assert!(wire.get(raw) == Some(&byte));
        raw += 1;
        if byte == b'"' {
            assert!(wire.get(raw) == Some(&b'"'));
            raw += 1;
        }
    }
    assert!(raw == *at);
    *at += usize::from(quoted);
    assert!(wire.get(*at) == Some(&separator));
    *at += 1;
}

#[kani::proof]
#[kani::unwind(3)]
fn tsv_rectangular_roundtrip() {
    let (a, b, x, y): ([u8; 1], [u8; 1], [u8; 1], [u8; 1]) = kani::any();
    let (x, y) = (prefix(&x), prefix(&y));
    let two: bool = kani::any();
    kani::assume(validate(&a).is_ok() && validate(x).is_ok());
    kani::assume(!two || (a != b && validate(&b).is_ok() && validate(y).is_ok()));
    let mut wire = Wire {
        data: [0; 20],
        len: 0,
    };
    wire.field(&a, 0);
    if two {
        wire.field(&b, 1);
    }
    assert!(wire.append(b"\n").is_ok());
    wire.field(x, 0);
    if two {
        wire.field(y, 1);
    }
    assert!(wire.append(b"\n").is_ok());
    let bytes = &wire.data[..wire.len];
    let mut at = 0;
    let separator = if two { TAB } else { b'\n' };
    readback(bytes, &mut at, &a, separator);
    if two {
        readback(bytes, &mut at, &b, b'\n');
    }
    readback(bytes, &mut at, x, separator);
    if two {
        readback(bytes, &mut at, y, b'\n');
    }
    assert!(at == bytes.len());
    kani::cover!(!two && x.is_empty(), "single empty data field");
    kani::cover!(two && x == b"\t" && y == b"\"", "tab and doubled quote");
    kani::cover!(two && x == b"\r" && y == b"\n", "both line separators");
}
