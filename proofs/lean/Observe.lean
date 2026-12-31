-- SPDX-License-Identifier: Apache-2.0
import Release22
import Lean.Data.Json

/-! Independent, fixed inputs. The checker compares the candidate's output
    with these predictions; the candidate never supplies code to Lean. -/
open RecoveredNumbers Deploy

def boundary : List Int := [-9223372036854775808,-9007199254740993,-9007199254740992,
  -3,-1,0,1,2,3,9007199254740992,9007199254740993,9223372036854775807,
  9223372036854775808,9223372036854775809,18446744073709551615]

def bytes (s : String) := s.toUTF8.data.toList.map UInt8.toNat

def platforms : List (String × Platform) := [("pod",.pod),("nixos",.nixos),("quadlet",.quadlet)]

def needName : Stack.Demand → Option String
  | .configBinding => some "configBinding"
  | .launch .replicas => some "replicas"
  | .launch .launchPolicy => some "launchPolicy"
  | .launch .rollout => some "rollout"
  | .launch .placement => some "placement"
  | .launch .readiness => some "readiness"
  | .launch .service => some "service"
  | .launch .credentials => some "credentials"
  | _ => none

namespace Startup
open Rollout Lean

def key (k : Key) : Json :=
  let platform := match k.backend with
    | .kubernetes => "kubernetes"
    | .nixos => "nixos"
    | .quadlet => "quadlet"
  .arr #[.str platform, toJson k.realm, toJson k.kind, toJson k.name]

def edge (e : Edge) : Json :=
  let mode := match e.mode with
    | .order => "order"
    | .required => "required"
    | .resource => "resource"
    | .ready => "ready"
    | .soft => "soft"
  Json.mkObj [("serial", toJson e.serial), ("provider", key e.provider),
    ("consumer", key e.consumer), ("mode", .str mode), ("condition", toJson e.condition)]

def observation (r : Rollout.Record) : Json :=
  Json.mkObj [("generation", toJson r.generation), ("edge", edge r.edge),
    ("boundary", toJson r.boundary), ("passed", toJson r.passed)]

def emitPanel : IO Unit := do
  let p := Rollout.workload
  let some s := propose p | throw (IO.userError "infeasible worked plan")
  let plan := Json.mkObj [("generation", toJson p.generation), ("catalog", toJson (p.catalog.map key)),
    ("selected", toJson (p.selected.map key)), ("edges", toJson (p.edges.map edge))]
  let slots := s.map fun a => Json.mkObj [("key",key a.key),("wave",toJson a.wave)]
  let cases := [supplied, supplied.reverse, supplied.tail, supplied ++ supplied,
    supplied.map (fun r => {r with generation := r.generation - 1}),
    supplied.map (fun r => {r with boundary := r.boundary + 1}),
    supplied.map (fun r => {r with passed := false})]
  let tests := cases.map fun rows => Json.mkObj [("rows", toJson (rows.map observation)),
    ("supported", toJson (Rollout.review p s rows))]
  IO.println s!"startup\t{plan.compress}\t{(toJson slots).compress}\t{(toJson tests).compress}"

end Startup

/-- All one- and two-field rows over two symbols, in both orders,
    including repeated fields. Empty names are separate negative controls. -/
def shortRows (a b : Codec.Bytes) : List (List Codec.Bytes) :=
  [[a], [b], [a,a], [a,b], [b,a], [b,b]]

def emitTables : IO Unit := do
  let headers := shortRows (bytes "a") (bytes "b") ++ [[[], bytes "a"], [bytes "b", []]]
  for h in headers do
    for r in shortRows (bytes "0") (bytes "x") do
      let t := [h, r]
      let src := Release22.tableWire 9 t
      if Release22.rectangular t then
        let out := Release22.tableWire 44 t
        unless src.foldr (Release22.tableStep 9) [] == t &&
            out.foldr (Release22.tableStep 44) [] == t do
          throw (IO.userError "table disagreement")
        IO.println s!"tsv\t{src}\tok\t{out}"
      else
        let code := if h.any List.isEmpty then "csv_empty_name"
          else if ¬ h.Nodup then "csv_duplicate_name" else "csv_width"
        IO.println s!"tsv\t{src}\t{code}\t[]"

def main : IO Unit := do
  emitTables
  for a in boundary do
    for b in boundary do
      for (symbol,op) in [("+",Op.add),("-",.sub),("*",.mul),("/",.div),("%",.rem)] do
        let e := Machine.Expr.bin op (.lit a) (.lit b)
        if let some z := Machine.evaluate e then
          let mut tests := ""
          for cut in [z - 1, z, z + 1].filterMap bounded do
            let decisions := flags z cut
            unless Machine.page 2 e cut z decisions do throw (IO.userError "machine disagreement")
            let bits := String.join (decisions.map fun b => if b then "1" else "0")
            tests := tests ++ s!"\t{cut}:{bits}"
          IO.println s!"math\t{a}\t{symbol}\t{b}\t{z}{tests}"
        else
          -- A non-integral quotient is outside this integer model. Only zero
          -- divisors and arithmetic overflow predict a renderer refusal here.
          unless op = Op.div ∧ b ≠ 0 ∧ a ≠ a.tdiv b * b do
            IO.println s!"refuse\t{a}\t{symbol}\t{b}"
  for (j,t) in CodecCases.captures do
    let some d := Codec.read .json j | throw (IO.userError "invalid canonical JSON")
    let f := Release22.compact d
    unless Release22.checked t j f t do throw (IO.userError "codec disagreement")
    IO.println s!"codec\t{j}\t{t}\t{f}"
  -- Both conversions and the page are valid in isolation. Keep each complete
  -- document tuple together when testing its agreement with the same page.
  let bits := flags 1 1
  unless Machine.page 2 Machine.case975 1 1 bits do throw (IO.userError "invalid threshold page")
  for d in [Codec.sample, Codec.rounded] do
    let j := Codec.json d
    let t := Codec.toml d
    let f := Release22.compact d
    unless Release22.checked t j f t do throw (IO.userError "invalid threshold document")
    let accepted := Release22.thresholdPage Machine.case975 1 1 bits t j f t
    IO.println s!"thresholdPage\t{j}\t{accepted}"
  let pending := Stack.blocked [Stack.portable] Stack.inventory [.launch .image]
  let some names := pending.mapM needName | throw (IO.userError "unknown stack demand")
  IO.println ("stack\t" ++ String.intercalate "\t" names)
  Startup.emitPanel
  for (fromName,i) in platforms do
    for (toName,t) in platforms do
      if i != t then
        let source := emit i DeployWire.reviewer
        let some candidate := Release22.preview [] only t source
          | throw (IO.userError "missing launch")
        let some text := DeployWire.artifact candidate | throw (IO.userError "missing image")
        unless Release22.preview Stack.inventory only t source == none do
          throw (IO.userError "stack escaped review")
        IO.println s!"launch\t{fromName}\t{toName}\t{bytes (DeployWire.file i)}\t{bytes text}"
