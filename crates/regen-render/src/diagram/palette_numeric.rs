// SPDX-License-Identifier: Apache-2.0
// Pinned sRGB EOTF rounded to millionths. Runtime color policy uses integers only.
const LINEAR: [u32; 256] = [
    0, 304, 607, 911, 1214, 1518, 1821, 2125, 2428, 2732, 3035, 3347, 3677, 4025, 4391, 4777, 5182,
    5605, 6049, 6512, 6995, 7499, 8023, 8568, 9134, 9721, 10330, 10960, 11612, 12286, 12983, 13702,
    14444, 15209, 15996, 16807, 17642, 18500, 19382, 20289, 21219, 22174, 23153, 24158, 25187,
    26241, 27321, 28426, 29557, 30713, 31896, 33105, 34340, 35601, 36889, 38204, 39546, 40915,
    42311, 43735, 45186, 46665, 48172, 49707, 51269, 52861, 54480, 56128, 57805, 59511, 61246,
    63010, 64803, 66626, 68478, 70360, 72272, 74214, 76185, 78187, 80220, 82283, 84376, 86500,
    88656, 90842, 93059, 95307, 97587, 99899, 102242, 104616, 107023, 109462, 111932, 114435,
    116971, 119538, 122139, 124772, 127438, 130136, 132868, 135633, 138432, 141263, 144128, 147027,
    149960, 152926, 155926, 158961, 162029, 165132, 168269, 171441, 174647, 177888, 181164, 184475,
    187821, 191202, 194618, 198069, 201556, 205079, 208637, 212231, 215861, 219526, 223228, 226966,
    230740, 234551, 238398, 242281, 246201, 250158, 254152, 258183, 262251, 266356, 270498, 274677,
    278894, 283149, 287441, 291771, 296138, 300544, 304987, 309469, 313989, 318547, 323143, 327778,
    332452, 337164, 341914, 346704, 351533, 356400, 361307, 366253, 371238, 376262, 381326, 386429,
    391572, 396755, 401978, 407240, 412543, 417885, 423268, 428690, 434154, 439657, 445201, 450786,
    456411, 462077, 467784, 473531, 479320, 485150, 491021, 496933, 502886, 508881, 514918, 520996,
    527115, 533276, 539479, 545724, 552011, 558340, 564712, 571125, 577580, 584078, 590619, 597202,
    603827, 610496, 617207, 623960, 630757, 637597, 644480, 651406, 658375, 665387, 672443, 679542,
    686685, 693872, 701102, 708376, 715694, 723055, 730461, 737910, 745404, 752942, 760525, 768151,
    775822, 783538, 791298, 799103, 806952, 814847, 822786, 830770, 838799, 846873, 854993, 863157,
    871367, 879622, 887923, 896269, 904661, 913099, 921582, 930111, 938686, 947307, 955973, 964686,
    973445, 982251, 991102, 1000000,
];
pub(super) fn hash(bytes: &[u8]) -> u64 {
    bytes.iter().fold(14695981039346656037u64, |h, b| {
        (h ^ u64::from(*b)).wrapping_mul(1099511628211)
    })
}
pub(super) fn rgb(s: &str) -> Result<[u8; 3]> {
    let b = s.as_bytes();
    if b.len() != 7 || b[0] != b'#' || !b[1..].iter().all(u8::is_ascii_hexdigit) {
        return Err(invalid("color must be exact #RRGGBB"));
    }
    Ok([
        u8::from_str_radix(&s[1..3], 16).unwrap(),
        u8::from_str_radix(&s[3..5], 16).unwrap(),
        u8::from_str_radix(&s[5..7], 16).unwrap(),
    ])
}
pub(super) fn hex(c: [u8; 3]) -> String {
    format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2])
}
pub(super) fn hsl(c: [u8; 3]) -> (i32, i32, i32) {
    let [r, g, b] = c.map(i32::from);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let d = max - min;
    let l = (max + min) * 100 / 510;
    if d == 0 {
        return (0, 0, l);
    }
    let s = d * 100 / (255 - (max + min - 255).abs());
    let h = if max == r {
        60 * (g - b) / d
    } else if max == g {
        120 + 60 * (b - r) / d
    } else {
        240 + 60 * (r - g) / d
    };
    (h.rem_euclid(360), s, l)
}
pub(super) fn from_hsl(h: i32, s: i32, l: i32) -> [u8; 3] {
    let h = h.rem_euclid(360);
    let s = s.clamp(0, 100);
    let l = l.clamp(0, 100);
    let c = (100 - (2 * l - 100).abs()) * s;
    let x = c * (60 - ((h % 120) - 60).abs()) / 60;
    let m = l * 100 - c / 2;
    let (r, g, b) = match h / 60 {
        0 => (c, x, 0),
        1 => (x, c, 0),
        2 => (0, c, x),
        3 => (0, x, c),
        4 => (x, 0, c),
        _ => (c, 0, x),
    };
    [r, g, b].map(|v| ((v + m) * 255 / 10000).clamp(0, 255) as u8)
}
fn luminance(c: [u8; 3]) -> u64 {
    (2126 * u64::from(LINEAR[usize::from(c[0])])
        + 7152 * u64::from(LINEAR[usize::from(c[1])])
        + 722 * u64::from(LINEAR[usize::from(c[2])]))
        / 10000
}
fn contrast(a: [u8; 3], b: [u8; 3], numerator: u64, denominator: u64) -> bool {
    let a = luminance(a);
    let b = luminance(b);
    (a.max(b) + 50000) * denominator >= (a.min(b) + 50000) * numerator
}
fn mix(a: [u8; 3], b: [u8; 3], percent: u8) -> [u8; 3] {
    std::array::from_fn(|i| {
        ((u32::from(a[i]) * u32::from(percent) + u32::from(b[i]) * (100 - u32::from(percent)) + 50)
            / 100) as u8
    })
}
/// First integer-percent lightness step toward black or white, at the base's
/// own hue and saturation, that `accept` admits. Step zero is the exact base.
fn readable(base: [u8; 3], accept: impl Fn([u8; 3]) -> bool) -> [u8; 3] {
    let (h, s, l) = hsl(base);
    for amount in 0..=100i32 {
        let mut candidates = if amount == 0 {
            [base, base]
        } else {
            [
                from_hsl(h, s, l - l * amount / 100),
                from_hsl(h, s, l + (100 - l) * amount / 100),
            ]
        };
        if luminance(base) < 500000 {
            candidates.reverse();
        }
        for c in candidates {
            if accept(c) {
                return c;
            }
        }
    }
    unreachable!("bounded reading surfaces share a readable black/white pole")
}
/// Pinned reading planes. `ink` is the name color whenever it is readable.
#[derive(Clone, Copy)]
struct Plane {
    paper: [u8; 3],
    secondary: [u8; 3],
    ink: [u8; 3],
}
const LIGHT: Plane = Plane { paper: [236, 235, 240], secondary: [245, 243, 247], ink: [33, 34, 43] };
const DARK: Plane = Plane { paper: [16, 18, 22], secondary: [25, 29, 32], ink: [245, 247, 250] };
/// Hue reads through outline and label at text contrast on both planes. The
/// fill is a restrained tint of that readable hue, and names stay in ink.
fn paint(base: [u8; 3], tint: u8, plane: Plane) -> Paint {
    let planes = |c| contrast(c, plane.paper, 9, 2) && contrast(c, plane.secondary, 9, 2);
    let label = readable(base, planes);
    let fill = mix(label, plane.paper, tint);
    let stroke = readable(base, |c| planes(c) && contrast(c, fill, 3, 1));
    let text = readable(plane.ink, |c| contrast(c, fill, 9, 2) && contrast(c, plane.secondary, 9, 2));
    Paint {
        fill: hex(fill),
        stroke: hex(stroke),
        text: hex(text),
        label: hex(label),
    }
}
pub(super) fn style(base: [u8; 3], tint: u8) -> Style {
    Style {
        light: paint(base, tint, LIGHT),
        dark: paint(base, tint, DARK),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_paints_keep_ink_names_and_text_grade_outlines_on_both_planes() {
        for color in [
            [0, 0, 0],
            [255, 255, 255],
            [255, 0, 0],
            [0, 255, 0],
            [0, 0, 255],
            [255, 255, 0],
            [0, 255, 255],
            [255, 0, 255],
            [56, 95, 134],
            [121, 94, 145],
            [125, 125, 125],
            [98, 98, 98],
        ] {
            for tint in [0, 14, 40] {
                let style = style(color, tint);
                for (paint, plane) in [(style.light, LIGHT), (style.dark, DARK)] {
                    let fill = rgb(&paint.fill).unwrap();
                    let (text, label, stroke) = (rgb(&paint.text).unwrap(), rgb(&paint.label).unwrap(), rgb(&paint.stroke).unwrap());
                    for surface in [plane.paper, plane.secondary] {
                        assert!(contrast(label, surface, 9, 2));
                        assert!(contrast(stroke, surface, 9, 2));
                    }
                    assert!(contrast(stroke, fill, 3, 1));
                    assert!(contrast(text, fill, 9, 2));
                    assert!(contrast(text, plane.secondary, 9, 2));
                    // Hue changes only outline, label and tint: names stay in ink
                    // unless an extreme tint needs a stronger pole.
                    if tint <= 14 {
                        assert_eq!(text, plane.ink);
                    }
                }
            }
        }
        // Lightness steps keep the base hue and saturation in both appearances.
        let brand = style([94, 68, 127], 14);
        assert_eq!((brand.light.fill.as_str(), brand.light.stroke.as_str(), brand.light.text.as_str()), ("#D8D4E0", "#5E447F", "#21222B"));
        assert_eq!((brand.dark.stroke.as_str(), brand.dark.text.as_str()), ("#947AB7", "#F5F7FA"));
        assert_eq!(readable([94, 68, 127], |_| true), [94, 68, 127]);
        assert_eq!(readable([94, 68, 127], |c| c == [255, 255, 255]), [255, 255, 255]);
        assert_eq!(readable([200, 190, 220], |c| c == [0, 0, 0]), [0, 0, 0]);
        for invalid in [
            "#123",
            "#abcdef00",
            "red",
            "#１２３４５６",
            "#GG1122",
            " #112233",
        ] {
            assert!(rgb(invalid).is_err());
        }
        assert_eq!(hash(b""), 14695981039346656037);
        assert_eq!(hash(b"hello"), 0xa430d84680aabd0b);
        assert_eq!(luminance([0, 0, 0]), 0);
        assert_eq!(luminance([255, 255, 255]), 1_000_000);
        assert_eq!(rgb("#abC123").unwrap(), [171, 193, 35]);
    }
}
