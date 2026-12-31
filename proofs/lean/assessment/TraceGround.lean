import TraceOnline
import TraceOntology

/- Executable controls for the trace model. The seven source symbols denote
   one small JSON object. The context and test history are synthetic. -/
namespace TraceGround
open Trace

def suite : Events.Key := ⟨18,0,1,0⟩
def rows : Events.Key := ⟨18,0,2,0⟩
def numbers : Events.Key := ⟨18,1,3,1⟩
def calls : List Events.Item :=
  [⟨suite,none,0⟩,⟨rows,some suite,1⟩,⟨numbers,some suite,1⟩]
def a : Edge := ⟨1,rows,17⟩
def b : Edge := ⟨2,rows,18⟩
def c : Edge := ⟨3,numbers,17⟩
def d : Edge := ⟨4,numbers,19⟩
def plan : Plan := ⟨⟨8,7,2⟩,18,[123,34,120,34,58,49,125],[17,18,19],calls,[a,b,c,d]⟩
def log : List Events.Event :=
  [.finish numbers .pass,.start suite none,.finish suite .pass,.start rows (some suite),
   .start numbers (some suite),.finish rows .pass]
def evidence (xs : List Edge) : Evidence := ⟨xs.map (fun x => .recorded (Trace.bind plan x)),log⟩
def observedRun : Evidence := evidence [c,d,b,a]
def rules : List TraceOntology.ScopedRule :=
  [⟨plan.scope,(17,20)⟩,⟨plan.scope,(20,21)⟩,⟨plan.scope,(21,17)⟩,
   ⟨{plan.scope with revision := 6},(21,22)⟩]

-- T01–T05. Reordering, parallel occurrences, serial collisions, omissions and surplus.
example : accept plan observedRun = true := by decide +kernel
example : accept {plan with edges := [a,b,c,d,{b with serial := 5}]}
    (evidence [c,d,b,{b with serial := 5},a]) = true := by decide +kernel
example : planCheck {plan with edges := [a,b,c,{d with serial := 3}]} = false := by decide +kernel
example : accept plan (evidence [a,b,c]) = false := by decide +kernel
example : accept plan (evidence [a,b,c,d,a]) = false := by decide +kernel

-- T06–T10. Repeated rows, degree-preserving rewiring, missing approval and missing keys.
example : accept plan (evidence [a,b,c,c]) = false := by decide +kernel
example : accept plan (evidence [a,{b with target := 19},c,{d with target := 18}]) = false := by decide +kernel
example : planCheck {plan with approved := [17,18]} = false := by decide +kernel
example : planCheck {plan with approved := [17,18,19,20]} = false := by decide +kernel
example : planCheck {plan with edges := [a,b,c,{d with test := {numbers with attempt := 0}}]} = false := by decide +kernel

-- T11–T15. Metadata collisions and parent mismatch.
example : accept {plan with source := [123,34,120,34,58,48,125]} observedRun = false := by decide +kernel
example : accept {plan with scope := {plan.scope with revision := 6}} observedRun = false := by decide +kernel
example : accept {plan with scope := {plan.scope with issuer := 9}} observedRun = false := by decide +kernel
example : accept {plan with scope := {plan.scope with domain := 1}} observedRun = false := by decide +kernel
example : accept plan {observedRun with events := log.set 4 (.start numbers (some rows))} = false := by decide +kernel

-- T16–T20. Open or negative histories, wrong shard, inferred replacement, extra annotations.
example : accept plan {observedRun with events := log.tail} = false := by decide +kernel
example : accept plan {observedRun with events := log.set 0 (.finish numbers .absent)} = false := by decide +kernel
example : accept plan {observedRun with events := log.set 0 (.finish {numbers with shard := 0} .pass)} = false := by decide +kernel
example : accept plan {observedRun with rows := observedRun.rows.set 0 (.inferred (Trace.bind plan c))} = false := by decide +kernel
example : accept plan (TraceOntology.enrich rules observedRun) = true := by decide +kernel

def chunks : List (List TraceOnline.Msg) :=
  [[.inr (.finish numbers .pass),.inl (.recorded (Trace.bind plan c))],[],
   [.inr (.start suite none),.inr (.finish suite .pass),.inl (.inferred (Trace.bind plan c)),
    .inl (.recorded (Trace.bind plan a)),.inl (.recorded (Trace.bind plan b))],
   [.inr (.start rows (some suite)),.inl (.recorded (Trace.bind plan d)),
    .inr (.start numbers (some suite)),.inr (.finish rows .pass)]]

-- T21–T25. Interleaving, prefix, extension, irrevocable failure, tolerated inference.
example : TraceOnline.finish (Delivery.pump TraceOnline.step (TraceOnline.boot plan) chunks) = true := by decide +kernel
example : TraceOnline.monitor plan (chunks.flatten.take 10) = false := by decide +kernel
example : TraceOnline.monitor plan (chunks.flatten ++ [.inr (.finish rows .pass)]) = false := by decide +kernel
example : TraceOnline.scan (TraceOnline.boot plan) (.inr (.finish rows .fail)::chunks.flatten) = none := by decide +kernel
example : TraceOnline.monitor plan (chunks.flatten ++ [.inl (.inferred (Trace.bind plan d))]) = true := by decide +kernel

-- T26–T30. Cyclic closure, foreign revision, promotion outside plan, empty baseline, wrong run.
example : TraceOntology.relabel (Trace.bind plan a) 21 ∈ TraceOntology.claims rules observedRun := by decide +kernel
example : TraceOntology.relabel (Trace.bind plan a) 22 ∉ TraceOntology.claims rules observedRun := by decide +kernel
example : accept plan {observedRun with rows := .recorded (TraceOntology.relabel (Trace.bind plan a) 21) :: observedRun.rows} = false := by decide +kernel
example : planCheck {plan with source := []} = false := by decide +kernel
example : planCheck {plan with run := 19} = false := by decide +kernel

end TraceGround
