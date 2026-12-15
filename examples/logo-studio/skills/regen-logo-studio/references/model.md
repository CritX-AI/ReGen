# The Cut Aperture model and its variants

A `regen.logo-state/1` study records the name, four ribbon colors, their placement and four integer geometry controls.

The name accepts up to 64 Unicode scalars and no control characters. Supply colors as `#RRGGBB`. Assign each color to one ribbon using a permutation of `[0,1,2,3]`.

| Control | Inclusive range | Model default |
| --- | --- | --- |
| weight `w` | 6–18 | 10 |
| aperture `a` | 16–40 | 28 |
| cut `c` | 4–20 | 10 |
| twist `t` | −20–20 | 0 |

The model constructs four closed cubic ribbons, each rotated `i × 90°` about `(80,80)` in a 160-unit square. Its one-segment path is below; `t/2` uses Rust integer division toward zero, **not** a floating-point approximation:

```text
M (80-c) 18
C (112+t/2) 18, 142 (42-t/2), 142 80
L (142-w) (80-c)
C (142-w) (42+w), (112+t/2) (18+w), (80-c+w) (80+a)
L (80-a) (80+a-w)
C (80-a-w) (80-c+w), (18+w) (80-c), 18 (80-c)
Z
```

Each segment uses `colors[mapping[i]]` in the model's same-color gradient (opacity 1 to .62), plus its exact white .3-opacity/.7-width cubic edge. This description supports inspection; **render and export the Rust-produced SVG unchanged**, never implement these formulas in page code.

- **mark:** `viewBox="0 0 160 160"`, unchanged model symbol; displayed at 96px in the contextual strip.
- **avatar:** same square, symbol group `translate(16 16) scale(0.8)`; displayed at 48px.
- **signature:** `viewBox="0 0 640 160"`, symbol plus escaped authored name at `(186,92)`, size 28, weight 600, first palette color; text length `min(scalar_count × 17,430)`. Context strip width 240px. Its SVG requests Space Grotesk but does not embed font outlines: isolated image documents and downloaded files can use a fallback. Do not claim exact exported typography without independent inspection.
