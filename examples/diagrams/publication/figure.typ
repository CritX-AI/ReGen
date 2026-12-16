  // Layout width at 9 pt node names: 14.8 cm. Wider than an 8.5 cm text column.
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
  let size-name = 12 * unit
  let size-group = 14 * unit
  let size-prose = 12 * unit
  let size-technical = 9 * unit
  let size-label = 8 * unit
  // palette-1: node-step
  let palette-1-fill = rgb("CFD2DB")
  let palette-1-stroke = rgb("1D3A57")
  let palette-1-ink = rgb("21222B")
  let node-step = (stroke: palette-1-stroke + 0.35pt, fill: palette-1-fill)
  let node-step-text = (fill: palette-1-ink,)
  // palette-2: node-start
  let palette-2-fill = rgb("D7CED7")
  let palette-2-stroke = rgb("571D3A")
  let palette-2-ink = palette-1-ink
  let node-start = (stroke: palette-2-stroke + 0.35pt, fill: palette-2-fill)
  let node-start-text = (fill: palette-2-ink,)
  // palette-7: node-end
  let palette-7-fill = rgb("D3D9E5")
  let palette-7-stroke = rgb("396DA2")
  let palette-7-ink = palette-1-ink
  let node-end = (stroke: palette-7-stroke + 0.35pt, fill: palette-7-fill)
  let node-end-text = (fill: palette-7-ink,)
  // palette-8: edge-flow
  let palette-8-stroke = rgb("B13E77")
  let palette-8-ink = palette-1-ink
  let edge-flow = (stroke: palette-8-stroke + 0.35pt, fill: none)
  let edge-flow-text = (fill: palette-8-ink,)
  // palette-9: node-decision
  let palette-9-fill = rgb("D6DAD4")
  let palette-9-stroke = rgb("4F7429")
  let palette-9-ink = palette-1-ink
  let node-decision = (stroke: palette-9-stroke + 0.35pt, fill: palette-9-fill)
  let node-decision-text = (fill: palette-9-ink,)
  // View review
  // Node start
  let width-n-start = 128.00
  let title-n-start = box(width: (width-n-start - 32.00) * unit, align(left, text(size: size-name, ..node-start-text, "Draft available")))
  let growth-n-start = calc.max(0pt, measure(title-n-start).height - 14.00 * unit)
  frame("n-start", (142.000,-40.000), width-n-start, 48.00 * unit + growth-n-start)
  // Node inspect
  let width-n-inspect = 148.00
  let title-n-inspect = box(width: (width-n-inspect - 32.00) * unit, align(left, text(size: size-name, ..node-step-text, "Review semantics")))
  let growth-n-inspect = calc.max(0pt, measure(title-n-inspect).height - 14.00 * unit)
  frame("n-inspect", (142.000,-142.000), width-n-inspect, 68.00 * unit + growth-n-inspect)
  // Node decision
  let width-n-decision = 252.00
  let title-n-decision = box(width: (width-n-decision - 126.00) * unit, align(center, text(size: size-name, ..node-decision-text, "Ready to publish?")))
  let growth-n-decision = calc.max(0pt, measure(title-n-decision).height - 14.00 * unit)
  frame("n-decision", (142.000,-252.000), width-n-decision, 64.00 * unit + growth-n-decision)
  // Node revise
  let width-n-revise = 172.00
  let title-n-revise = box(width: (width-n-revise - 32.00) * unit, align(left, text(size: size-name, ..node-step-text, "Revise the draft")))
  let growth-n-revise = calc.max(0pt, measure(title-n-revise).height - 14.00 * unit)
  frame("n-revise", (102.000,-374.000), width-n-revise, 68.00 * unit + growth-n-revise)
  // Node render
  let width-n-render = 184.00
  let title-n-render = box(width: (width-n-render - 32.00) * unit, align(left, text(size: size-name, ..node-step-text, "Request rendering")))
  let growth-n-render = calc.max(0pt, measure(title-n-render).height - 14.00 * unit)
  frame("n-render", (304.000,-374.000), width-n-render, 68.00 * unit + growth-n-render)
  // Node done
  let width-n-done = 156.00
  let title-n-done = box(width: (width-n-done - 32.00) * unit, align(left, text(size: size-name, ..node-end-text, "Presentation ready")))
  let growth-n-done = calc.max(0pt, measure(title-n-done).height - 14.00 * unit)
  frame("n-done", (304.000,-476.000), width-n-done, 48.00 * unit + growth-n-done)
  // Node stop
  let width-n-stop = 124.00
  let title-n-stop = box(width: (width-n-stop - 32.00) * unit, align(left, text(size: size-name, ..node-end-text, "Draft withheld")))
  let growth-n-stop = calc.max(0pt, measure(title-n-stop).height - 14.00 * unit)
  frame("n-stop", (482.000,-374.000), width-n-stop, 68.00 * unit + growth-n-stop)
  // Edge start-inspect: start -> inspect
  line(port("n-start", 50.0000%, 100.0000%, 0.000, 0.000), port("n-inspect", 50.0000%, 0.0000%, 0.000, 0.000), ..edge-flow, mark: (end: (symbol: "triangle", fill: edge-flow.stroke.paint,), ), fill: none)
  // Edge inspect-decision: inspect -> decision
  line(port("n-inspect", 50.0000%, 100.0000%, 0.000, 0.000), port("n-decision", 50.0000%, 0.0000%, 0.000, 0.000), ..edge-flow, mark: (end: (symbol: "triangle", fill: edge-flow.stroke.paint,), ), fill: none)
  // Edge render-done: render -> done
  line(port("n-render", 50.0000%, 100.0000%, 0.000, 0.000), port("n-done", 50.0000%, 0.0000%, 0.000, 0.000), ..edge-flow, mark: (end: (symbol: "triangle", fill: edge-flow.stroke.paint,), ), fill: none)
  // Edge decision-revise: decision -> revise
  line(port("n-decision", 18.2540%, 100.0000%, 40.000, 10.159), port("n-revise", 50.0000%, 0.0000%, 0.000, 0.000), ..edge-flow, mark: (end: (symbol: "triangle", fill: edge-flow.stroke.paint,), ), fill: none)
  // Edge revise-decision: revise -> decision
  line(port("n-revise", 41.4286%, 0.0000%, 2.743, 0.000), port("n-decision", 8.7302%, 100.0000%, 52.000, 13.206), ..edge-flow, mark: (end: (symbol: "triangle", fill: edge-flow.stroke.paint,), ), fill: none)
  // Edge decision-render: decision -> render
  line(port("n-decision", 100.0000%, 68.1406%, -10.000, 9.070), port("n-render", 19.7368%, 0.0000%, 9.684, 0.000), ..edge-flow, mark: (end: (symbol: "triangle", fill: edge-flow.stroke.paint,), ), fill: none)
  // Edge decision-stop: decision -> stop
  line(port("n-decision", 100.0000%, 50.0000%, 0.000, 0.000), (to: ("n-decision.center", 50%, "n-stop.center"), rel: (170.000,61.000)), port("n-stop", 50.0000%, 0.0000%, 0.000, 0.000), ..edge-flow, mark: (end: (symbol: "triangle", fill: edge-flow.stroke.paint,), ), fill: none)
  rect((to: ("n-decision.center", 50%, "n-render.center"), rel: (-22.000,8.640)), (to: ("n-decision.center", 50%, "n-render.center"), rel: (27.000,-11.360)), ..edge-flow, stroke: none, fill: white, radius: 2.000)
  content((to: ("n-decision.center", 50%, "n-render.center"), rel: (2.500,-5.360)), anchor: "base", text(size: size-label, ..edge-flow-text, "READY"))
  rect((to: ("n-decision.center", 50%, "n-revise.center"), rel: (-12.000,16.080)), (to: ("n-decision.center", 50%, "n-revise.center"), rel: (44.000,-3.920)), ..edge-flow, stroke: none, fill: white, radius: 2.000)
  content((to: ("n-decision.center", 50%, "n-revise.center"), rel: (16.000,2.080)), anchor: "base", text(size: size-label, ..edge-flow-text, "REVISE"))
  rect((to: ("n-decision.center", 50%, "n-stop.center"), rel: (28.500,89.000)), (to: ("n-decision.center", 50%, "n-stop.center"), rel: (97.500,69.000)), ..edge-flow, stroke: none, fill: white, radius: 2.000)
  content((to: ("n-decision.center", 50%, "n-stop.center"), rel: (63.000,75.000)), anchor: "base", text(size: size-label, ..edge-flow-text, "WITHHOLD"))
  rect((to: ("n-revise.center", 50%, "n-decision.center"), rel: (-96.000,25.000)), (to: ("n-revise.center", 50%, "n-decision.center"), rel: (-40.000,-11.000)), ..edge-flow, stroke: none, fill: white, radius: 2.000)
  content((to: ("n-revise.center", 50%, "n-decision.center"), rel: (-68.000,11.000)), anchor: "base", text(size: size-label, ..edge-flow-text, "REVIEW"))
  content((to: ("n-revise.center", 50%, "n-decision.center"), rel: (-68.000,-5.000)), anchor: "base", text(size: size-label, ..edge-flow-text, "AGAIN"))
  rect(port("n-start", 0.0000%, 0.0000%, 0.000, 0.000), port("n-start", 100.0000%, 100.0000%, 0.000, 0.000), ..node-start, radius: 16.000)
  content(port("n-start", 0.0000%, 0.0000%, 16.000, -17.000), title-n-start, anchor: "north-west", padding: 0pt)
  rect(port("n-inspect", 0.0000%, 0.0000%, 0.000, 0.000), port("n-inspect", 100.0000%, 100.0000%, 0.000, 0.000), ..node-step, radius: 6.000)
  content(port("n-inspect", 0.0000%, 0.0000%, 16.000, -15.000), title-n-inspect, anchor: "north-west", padding: 0pt)
  content(port("n-inspect", 0.0000%, 100.0000%, 16.000, 18.000), anchor: "base-west", text(size: size-technical, ..node-step-text, "source and scope"))
  line(port("n-decision", 50.0000%, 0.0000%, 0.000, 0.000), port("n-decision", 100.0000%, 50.0000%, 0.000, 0.000), port("n-decision", 50.0000%, 100.0000%, 0.000, 0.000), port("n-decision", 0.0000%, 50.0000%, 0.000, 0.000), ..node-decision, close: true)
  content(port("n-decision", 0.0000%, 0.0000%, 63.000, -25.000), title-n-decision, anchor: "north-west", padding: 0pt)
  rect(port("n-revise", 0.0000%, 0.0000%, 0.000, 0.000), port("n-revise", 100.0000%, 100.0000%, 0.000, 0.000), ..node-step, radius: 6.000)
  content(port("n-revise", 0.0000%, 0.0000%, 16.000, -15.000), title-n-revise, anchor: "north-west", padding: 0pt)
  content(port("n-revise", 0.0000%, 100.0000%, 16.000, 18.000), anchor: "base-west", text(size: size-technical, ..node-step-text, "preserve every record"))
  rect(port("n-render", 0.0000%, 0.0000%, 0.000, 0.000), port("n-render", 100.0000%, 100.0000%, 0.000, 0.000), ..node-step, radius: 6.000)
  content(port("n-render", 0.0000%, 0.0000%, 16.000, -15.000), title-n-render, anchor: "north-west", padding: 0pt)
  content(port("n-render", 0.0000%, 100.0000%, 16.000, 18.000), anchor: "base-west", text(size: size-technical, ..node-step-text, "normal native operation"))
  rect(port("n-done", 0.0000%, 0.0000%, 0.000, 0.000), port("n-done", 100.0000%, 100.0000%, 0.000, 0.000), ..node-end, radius: 16.000)
  rect(port("n-done", 0.0000%, 0.0000%, 4.000, -4.000), port("n-done", 100.0000%, 100.0000%, -4.000, 4.000), ..node-end, fill: none, radius: 12.000)
  content(port("n-done", 0.0000%, 0.0000%, 16.000, -17.000), title-n-done, anchor: "north-west", padding: 0pt)
  rect(port("n-stop", 0.0000%, 0.0000%, 0.000, 0.000), port("n-stop", 100.0000%, 100.0000%, 0.000, 0.000), ..node-end, radius: 16.000)
  rect(port("n-stop", 0.0000%, 0.0000%, 4.000, -4.000), port("n-stop", 100.0000%, 100.0000%, -4.000, 4.000), ..node-end, fill: none, radius: 12.000)
  content(port("n-stop", 0.0000%, 0.0000%, 16.000, -27.000), title-n-stop, anchor: "north-west", padding: 0pt)
})
