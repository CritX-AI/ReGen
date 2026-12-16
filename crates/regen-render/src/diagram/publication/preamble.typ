// One layout unit; node names are 12 units.
#let unit = 0.75pt
#import "@preview/cetz:0.4.2": canvas, draw
#set par(justify: false, leading: 0.65em, spacing: 1.2em, first-line-indent: 0pt, hanging-indent: 0pt)
#set align(left)
#context canvas(length: unit, {
  import draw: *
  let paper = (stroke: gray + 0.35pt, fill: white)
  let zone = paper
  let paper-text = (fill: black,)
  let port(n, u, v, x, y) = (to: ((n + ".west", u, n + ".east"), "|-", (n + ".north", v, n + ".south")), rel: (x, y))
  let frame(n, p, w, h) = content(p, box(width: w * unit, height: h), name: n, padding: 0pt)
