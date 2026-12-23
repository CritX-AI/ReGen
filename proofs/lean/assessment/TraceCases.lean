import Trace
/- Exact endpoints of the recovered 147 real products. Output grammars and
   source bytes are independently checked in trace/bind.py before elaboration.
   This file only certifies the literal projection and its comparison. -/
namespace TraceCases

abbrev Pairing := List (Nat × Nat)

def row (test mask : Nat) : Pairing :=
  ([0,1,2].filter (fun i => mask.testBit i)).map (fun i => (test,i))

def intend (a b : Nat) := row 0 a ++ row 1 b

def keys : List (Nat × Nat) :=
  (List.range' 1 7).flatMap (fun a => (List.range' 1 7).map (fun b => (a,b)))

def plans := keys.map (fun k => intend k.1 k.2)

structure Product where
  a : Nat
  b : Nat
  format : Nat
  seen : Pairing

def captures : List Product := [
  ⟨1,1,0,[(0, 0), (1, 0)]⟩,
  ⟨1,1,1,[(0, 0), (1, 0)]⟩,
  ⟨1,1,2,[(0, 0), (1, 0)]⟩,
  ⟨1,2,0,[(0, 0), (1, 1)]⟩,
  ⟨1,2,1,[(0, 0), (1, 1)]⟩,
  ⟨1,2,2,[(0, 0), (1, 1)]⟩,
  ⟨1,3,0,[(0, 0), (1, 0), (1, 1)]⟩,
  ⟨1,3,1,[(0, 0), (1, 0), (1, 1)]⟩,
  ⟨1,3,2,[(0, 0), (1, 0), (1, 1)]⟩,
  ⟨1,4,0,[(0, 0), (1, 2)]⟩,
  ⟨1,4,1,[(0, 0), (1, 2)]⟩,
  ⟨1,4,2,[(0, 0), (1, 2)]⟩,
  ⟨1,5,0,[(0, 0), (1, 0), (1, 2)]⟩,
  ⟨1,5,1,[(0, 0), (1, 0), (1, 2)]⟩,
  ⟨1,5,2,[(0, 0), (1, 0), (1, 2)]⟩,
  ⟨1,6,0,[(0, 0), (1, 1), (1, 2)]⟩,
  ⟨1,6,1,[(0, 0), (1, 1), (1, 2)]⟩,
  ⟨1,6,2,[(0, 0), (1, 1), (1, 2)]⟩,
  ⟨1,7,0,[(0, 0), (1, 0), (1, 1), (1, 2)]⟩,
  ⟨1,7,1,[(0, 0), (1, 0), (1, 1), (1, 2)]⟩,
  ⟨1,7,2,[(0, 0), (1, 0), (1, 1), (1, 2)]⟩,
  ⟨2,1,0,[(0, 1), (1, 0)]⟩,
  ⟨2,1,1,[(0, 1), (1, 0)]⟩,
  ⟨2,1,2,[(0, 1), (1, 0)]⟩,
  ⟨2,2,0,[(0, 1), (1, 1)]⟩,
  ⟨2,2,1,[(0, 1), (1, 1)]⟩,
  ⟨2,2,2,[(0, 1), (1, 1)]⟩,
  ⟨2,3,0,[(0, 1), (1, 0), (1, 1)]⟩,
  ⟨2,3,1,[(0, 1), (1, 0), (1, 1)]⟩,
  ⟨2,3,2,[(0, 1), (1, 0), (1, 1)]⟩,
  ⟨2,4,0,[(0, 1), (1, 2)]⟩,
  ⟨2,4,1,[(0, 1), (1, 2)]⟩,
  ⟨2,4,2,[(0, 1), (1, 2)]⟩,
  ⟨2,5,0,[(0, 1), (1, 0), (1, 2)]⟩,
  ⟨2,5,1,[(0, 1), (1, 0), (1, 2)]⟩,
  ⟨2,5,2,[(0, 1), (1, 0), (1, 2)]⟩,
  ⟨2,6,0,[(0, 1), (1, 1), (1, 2)]⟩,
  ⟨2,6,1,[(0, 1), (1, 1), (1, 2)]⟩,
  ⟨2,6,2,[(0, 1), (1, 1), (1, 2)]⟩,
  ⟨2,7,0,[(0, 1), (1, 0), (1, 1), (1, 2)]⟩,
  ⟨2,7,1,[(0, 1), (1, 0), (1, 1), (1, 2)]⟩,
  ⟨2,7,2,[(0, 1), (1, 0), (1, 1), (1, 2)]⟩,
  ⟨3,1,0,[(0, 0), (0, 1), (1, 0)]⟩,
  ⟨3,1,1,[(0, 0), (0, 1), (1, 0)]⟩,
  ⟨3,1,2,[(0, 0), (0, 1), (1, 0)]⟩,
  ⟨3,2,0,[(0, 0), (0, 1), (1, 1)]⟩,
  ⟨3,2,1,[(0, 0), (0, 1), (1, 1)]⟩,
  ⟨3,2,2,[(0, 0), (0, 1), (1, 1)]⟩,
  ⟨3,3,0,[(0, 0), (0, 1), (1, 0), (1, 1)]⟩,
  ⟨3,3,1,[(0, 0), (0, 1), (1, 0), (1, 1)]⟩,
  ⟨3,3,2,[(0, 0), (0, 1), (1, 0), (1, 1)]⟩,
  ⟨3,4,0,[(0, 0), (0, 1), (1, 2)]⟩,
  ⟨3,4,1,[(0, 0), (0, 1), (1, 2)]⟩,
  ⟨3,4,2,[(0, 0), (0, 1), (1, 2)]⟩,
  ⟨3,5,0,[(0, 0), (0, 1), (1, 0), (1, 2)]⟩,
  ⟨3,5,1,[(0, 0), (0, 1), (1, 0), (1, 2)]⟩,
  ⟨3,5,2,[(0, 0), (0, 1), (1, 0), (1, 2)]⟩,
  ⟨3,6,0,[(0, 0), (0, 1), (1, 1), (1, 2)]⟩,
  ⟨3,6,1,[(0, 0), (0, 1), (1, 1), (1, 2)]⟩,
  ⟨3,6,2,[(0, 0), (0, 1), (1, 1), (1, 2)]⟩,
  ⟨3,7,0,[(0, 0), (0, 1), (1, 0), (1, 1), (1, 2)]⟩,
  ⟨3,7,1,[(0, 0), (0, 1), (1, 0), (1, 1), (1, 2)]⟩,
  ⟨3,7,2,[(0, 0), (0, 1), (1, 0), (1, 1), (1, 2)]⟩,
  ⟨4,1,0,[(0, 2), (1, 0)]⟩,
  ⟨4,1,1,[(0, 2), (1, 0)]⟩,
  ⟨4,1,2,[(0, 2), (1, 0)]⟩,
  ⟨4,2,0,[(0, 2), (1, 1)]⟩,
  ⟨4,2,1,[(0, 2), (1, 1)]⟩,
  ⟨4,2,2,[(0, 2), (1, 1)]⟩,
  ⟨4,3,0,[(0, 2), (1, 0), (1, 1)]⟩,
  ⟨4,3,1,[(0, 2), (1, 0), (1, 1)]⟩,
  ⟨4,3,2,[(0, 2), (1, 0), (1, 1)]⟩,
  ⟨4,4,0,[(0, 2), (1, 2)]⟩,
  ⟨4,4,1,[(0, 2), (1, 2)]⟩,
  ⟨4,4,2,[(0, 2), (1, 2)]⟩,
  ⟨4,5,0,[(0, 2), (1, 0), (1, 2)]⟩,
  ⟨4,5,1,[(0, 2), (1, 0), (1, 2)]⟩,
  ⟨4,5,2,[(0, 2), (1, 0), (1, 2)]⟩,
  ⟨4,6,0,[(0, 2), (1, 1), (1, 2)]⟩,
  ⟨4,6,1,[(0, 2), (1, 1), (1, 2)]⟩,
  ⟨4,6,2,[(0, 2), (1, 1), (1, 2)]⟩,
  ⟨4,7,0,[(0, 2), (1, 0), (1, 1), (1, 2)]⟩,
  ⟨4,7,1,[(0, 2), (1, 0), (1, 1), (1, 2)]⟩,
  ⟨4,7,2,[(0, 2), (1, 0), (1, 1), (1, 2)]⟩,
  ⟨5,1,0,[(0, 0), (0, 2), (1, 0)]⟩,
  ⟨5,1,1,[(0, 0), (0, 2), (1, 0)]⟩,
  ⟨5,1,2,[(0, 0), (0, 2), (1, 0)]⟩,
  ⟨5,2,0,[(0, 0), (0, 2), (1, 1)]⟩,
  ⟨5,2,1,[(0, 0), (0, 2), (1, 1)]⟩,
  ⟨5,2,2,[(0, 0), (0, 2), (1, 1)]⟩,
  ⟨5,3,0,[(0, 0), (0, 2), (1, 0), (1, 1)]⟩,
  ⟨5,3,1,[(0, 0), (0, 2), (1, 0), (1, 1)]⟩,
  ⟨5,3,2,[(0, 0), (0, 2), (1, 0), (1, 1)]⟩,
  ⟨5,4,0,[(0, 0), (0, 2), (1, 2)]⟩,
  ⟨5,4,1,[(0, 0), (0, 2), (1, 2)]⟩,
  ⟨5,4,2,[(0, 0), (0, 2), (1, 2)]⟩,
  ⟨5,5,0,[(0, 0), (0, 2), (1, 0), (1, 2)]⟩,
  ⟨5,5,1,[(0, 0), (0, 2), (1, 0), (1, 2)]⟩,
  ⟨5,5,2,[(0, 0), (0, 2), (1, 0), (1, 2)]⟩,
  ⟨5,6,0,[(0, 0), (0, 2), (1, 1), (1, 2)]⟩,
  ⟨5,6,1,[(0, 0), (0, 2), (1, 1), (1, 2)]⟩,
  ⟨5,6,2,[(0, 0), (0, 2), (1, 1), (1, 2)]⟩,
  ⟨5,7,0,[(0, 0), (0, 2), (1, 0), (1, 1), (1, 2)]⟩,
  ⟨5,7,1,[(0, 0), (0, 2), (1, 0), (1, 1), (1, 2)]⟩,
  ⟨5,7,2,[(0, 0), (0, 2), (1, 0), (1, 1), (1, 2)]⟩,
  ⟨6,1,0,[(0, 1), (0, 2), (1, 0)]⟩,
  ⟨6,1,1,[(0, 1), (0, 2), (1, 0)]⟩,
  ⟨6,1,2,[(0, 1), (0, 2), (1, 0)]⟩,
  ⟨6,2,0,[(0, 1), (0, 2), (1, 1)]⟩,
  ⟨6,2,1,[(0, 1), (0, 2), (1, 1)]⟩,
  ⟨6,2,2,[(0, 1), (0, 2), (1, 1)]⟩,
  ⟨6,3,0,[(0, 1), (0, 2), (1, 0), (1, 1)]⟩,
  ⟨6,3,1,[(0, 1), (0, 2), (1, 0), (1, 1)]⟩,
  ⟨6,3,2,[(0, 1), (0, 2), (1, 0), (1, 1)]⟩,
  ⟨6,4,0,[(0, 1), (0, 2), (1, 2)]⟩,
  ⟨6,4,1,[(0, 1), (0, 2), (1, 2)]⟩,
  ⟨6,4,2,[(0, 1), (0, 2), (1, 2)]⟩,
  ⟨6,5,0,[(0, 1), (0, 2), (1, 0), (1, 2)]⟩,
  ⟨6,5,1,[(0, 1), (0, 2), (1, 0), (1, 2)]⟩,
  ⟨6,5,2,[(0, 1), (0, 2), (1, 0), (1, 2)]⟩,
  ⟨6,6,0,[(0, 1), (0, 2), (1, 1), (1, 2)]⟩,
  ⟨6,6,1,[(0, 1), (0, 2), (1, 1), (1, 2)]⟩,
  ⟨6,6,2,[(0, 1), (0, 2), (1, 1), (1, 2)]⟩,
  ⟨6,7,0,[(0, 1), (0, 2), (1, 0), (1, 1), (1, 2)]⟩,
  ⟨6,7,1,[(0, 1), (0, 2), (1, 0), (1, 1), (1, 2)]⟩,
  ⟨6,7,2,[(0, 1), (0, 2), (1, 0), (1, 1), (1, 2)]⟩,
  ⟨7,1,0,[(0, 0), (0, 1), (0, 2), (1, 0)]⟩,
  ⟨7,1,1,[(0, 0), (0, 1), (0, 2), (1, 0)]⟩,
  ⟨7,1,2,[(0, 0), (0, 1), (0, 2), (1, 0)]⟩,
  ⟨7,2,0,[(0, 0), (0, 1), (0, 2), (1, 1)]⟩,
  ⟨7,2,1,[(0, 0), (0, 1), (0, 2), (1, 1)]⟩,
  ⟨7,2,2,[(0, 0), (0, 1), (0, 2), (1, 1)]⟩,
  ⟨7,3,0,[(0, 0), (0, 1), (0, 2), (1, 0), (1, 1)]⟩,
  ⟨7,3,1,[(0, 0), (0, 1), (0, 2), (1, 0), (1, 1)]⟩,
  ⟨7,3,2,[(0, 0), (0, 1), (0, 2), (1, 0), (1, 1)]⟩,
  ⟨7,4,0,[(0, 0), (0, 1), (0, 2), (1, 2)]⟩,
  ⟨7,4,1,[(0, 0), (0, 1), (0, 2), (1, 2)]⟩,
  ⟨7,4,2,[(0, 0), (0, 1), (0, 2), (1, 2)]⟩,
  ⟨7,5,0,[(0, 0), (0, 1), (0, 2), (1, 0), (1, 2)]⟩,
  ⟨7,5,1,[(0, 0), (0, 1), (0, 2), (1, 0), (1, 2)]⟩,
  ⟨7,5,2,[(0, 0), (0, 1), (0, 2), (1, 0), (1, 2)]⟩,
  ⟨7,6,0,[(0, 0), (0, 1), (0, 2), (1, 1), (1, 2)]⟩,
  ⟨7,6,1,[(0, 0), (0, 1), (0, 2), (1, 1), (1, 2)]⟩,
  ⟨7,6,2,[(0, 0), (0, 1), (0, 2), (1, 1), (1, 2)]⟩,
  ⟨7,7,0,[(0, 0), (0, 1), (0, 2), (1, 0), (1, 1), (1, 2)]⟩,
  ⟨7,7,1,[(0, 0), (0, 1), (0, 2), (1, 0), (1, 1), (1, 2)]⟩,
  ⟨7,7,2,[(0, 0), (0, 1), (0, 2), (1, 0), (1, 1), (1, 2)]⟩
]

def expected (p : Product) := intend p.a p.b
def faithful (p : Product) := p.seen.isPerm (expected p)

def signature (xs : Pairing) :=
  (([0,1].map (fun n => (xs.map Prod.fst).count n)),
    [0,1,2].map (fun n => (xs.map Prod.snd).count n))

def directed (xs ys : Pairing) := xs.isPerm ys
def byDegree (xs ys : Pairing) := signature xs == signature ys
def byCount (xs ys : Pairing) := xs.length == ys.length

def scores (cmp : Pairing → Pairing → Bool) (xs : Pairing) := plans.countP (cmp xs)
def total (cmp : Pairing → Pairing → Bool) (ps : List Product) :=
  (ps.map (fun p => scores cmp p.seen)).sum

theorem directed_iff (xs ys : Pairing) :
    directed xs ys = true ↔ ∀ r, xs.count r = ys.count r := by
  rw [directed,List.isPerm_iff,List.perm_iff_count]

theorem faithful_projection (p : Trace.Plan) (e : Trace.Evidence)
    (h : Trace.accept p e = true) :
    directed ((Trace.observed e.rows).map (fun x => (x.edge.test.test,x.edge.target)))
      (p.edges.map (fun x => (x.test.test,x.target))) = true := by
  apply List.isPerm_iff.mpr
  simpa [Function.comp_def] using
    (Trace.lookup_directed h).map (fun x => (x.test.test,x.target))

theorem implies_degree {xs ys : Pairing} (h : directed xs ys = true) :
    byDegree xs ys = true := by
  have hp := List.isPerm_iff.mp h
  apply beq_iff_eq.mpr
  unfold signature
  exact Prod.ext (List.map_congr_left (fun n _ => (hp.map Prod.fst).count_eq n))
                 (List.map_congr_left (fun n _ => (hp.map Prod.snd).count_eq n))

theorem implies_count {xs ys : Pairing} (h : directed xs ys = true) :
    byCount xs ys = true := beq_iff_eq.mpr (List.isPerm_iff.mp h).length_eq

theorem degree_counterexample :
    byDegree (intend 3 5) (intend 5 3) = true ∧
    directed (intend 3 5) (intend 5 3) = false := by decide +kernel

theorem projection_not_converse :
    ∃ (p : Trace.Plan) (e : Trace.Evidence), Trace.Valid p ∧
      directed ((Trace.observed e.rows).map (fun x => (x.edge.test.test,x.edge.target)))
        (p.edges.map (fun x => (x.test.test,x.target))) = true ∧
      Events.credit p.items e.events = true ∧ Trace.accept p e = false := by
  let p := Trace.singleton 1 [65]
  let e := Trace.canonical (Trace.singleton 1 [66])
  exact ⟨p,e,Trace.singleton_valid _ _ (by decide),by decide +kernel⟩

set_option maxHeartbeats 1500000 in
theorem population :
    captures.map (fun p => (p.a,p.b,p.format)) =
      keys.flatMap (fun k => [0,1,2].map (fun f => (k.1,k.2,f))) ∧
    captures.length * plans.length = 7203 := by decide +kernel

set_option maxHeartbeats 1500000 in
theorem joint_fidelity : captures.all faithful = true := by decide +kernel

theorem each_output {p : Product} (h : p ∈ captures) :
    ∀ x, p.seen.count x = (expected p).count x :=
  (directed_iff _ _).mp ((List.all_eq_true.mp joint_fidelity) p h)

set_option maxHeartbeats 4000000 in
theorem exact_results : total directed captures = 147 := by decide +kernel

set_option maxHeartbeats 4000000 in
theorem degree_results : total byDegree captures = 219 := by decide +kernel

set_option maxHeartbeats 4000000 in
theorem count_results : total byCount captures = 2001 := by decide +kernel

theorem excess_accepts :
    total byDegree captures - total directed captures = 72 ∧
    total byCount captures - total directed captures = 1854 := by
  rw [degree_results,exact_results,count_results]
  decide

end TraceCases
