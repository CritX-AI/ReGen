import TraceIdentity

/- Positive unary inclusion rules. A finding under a specialized term can be
   located under its parents for review. Inferred labels are never raw runs. -/
namespace TraceOntology
open Trace

abbrev Rule := Nat × Nat
abbrev Catalog := List Rule

inductive Reach (rules : Catalog) (a : Nat) : Nat → Prop where
  | seed : Reach rules a a
  | via {x y : Nat} : Reach rules a x → (x,y) ∈ rules → Reach rules a y

def Closed (rules : Catalog) (known : List Nat) : Prop :=
  ∀ r ∈ rules, r.1 ∈ known → r.2 ∈ known

def next (rules : Catalog) (known : List Nat) : Option Rule :=
  rules.find? (fun r => decide (r.1 ∈ known ∧ r.2 ∉ known))

def saturate (rules : Catalog) : Nat → List Nat → List Nat
  | 0, known => known
  | n+1, known =>
      match next rules known with
      | none => known
      | some r => saturate rules n (r.2 :: known)

def reach (rules : Catalog) (a : Nat) := saturate rules rules.length [a]

variable {rs ss : Catalog} {known : List Nat} {a b c : Nat} {r : Rule}

theorem fresh (h : next rs known = some r) :
    r ∈ rs ∧ r.1 ∈ known ∧ r.2 ∉ known :=
  ⟨List.mem_of_find?_eq_some h,of_decide_eq_true (List.find?_some (p := fun s : Rule => decide (s.1 ∈ known ∧ s.2 ∉ known)) h)⟩

theorem fixed_iff : next rs known = none ↔ Closed rs known := by
  simp [next,List.find?_eq_none,Closed]

theorem retained (n : Nat) (rs : Catalog) (known : List Nat) :
    known ⊆ saturate rs n known := by
  induction n generalizing known with
  | zero => exact List.Subset.refl _
  | succ n ih =>
    rw [saturate]
    split
    · exact List.Subset.refl _
    · exact fun _ h => ih _ (List.mem_cons_of_mem _ h)

theorem no_repetition (n : Nat) (h : known.Nodup) :
    (saturate rs n known).Nodup := by
  induction n generalizing known with
  | zero => exact h
  | succ n ih =>
    rw [saturate]
    split
    · exact h
    · rename_i r hr
      exact ih (List.nodup_cons.mpr ⟨(fresh hr).2.2,h⟩)

theorem sound (n : Nat) (h : ∀ x ∈ known, Reach rs a x) :
    ∀ x ∈ saturate rs n known, Reach rs a x := by
  induction n generalizing known with
  | zero => exact h
  | succ n ih =>
    rw [saturate]
    split
    · exact h
    · rename_i r hr
      obtain ⟨rel,source,_⟩ := fresh hr
      apply ih
      intro x hx
      rcases List.mem_cons.mp hx with rfl | old
      · exact Reach.via (h _ source) rel
      · exact h _ old

/- The list of possible targets may itself have duplicates. Its length
   remains a valid upper bound on the number of distinct discoveries. -/
theorem sufficient (n : Nat) (pool : List Nat) (allTargets : rs.map Prod.snd ⊆ pool)
    (bound : pool.length ≤ n + known.length) (h : known.Nodup) (sub : known ⊆ pool) :
    Closed rs (saturate rs n known) := by
  induction n generalizing known with
  | zero =>
    rw [saturate,← fixed_iff]
    cases hx : next rs known with
    | none => rfl
    | some t =>
      obtain ⟨ht,_,hn⟩ := fresh hx
      have inside := allTargets (List.mem_map.mpr ⟨t,ht,rfl⟩)
      have hd : (t.2 :: known).Nodup := List.nodup_cons.mpr ⟨hn,h⟩
      have hh := hd.length_le_of_subset (List.cons_subset.mpr ⟨inside,sub⟩)
      rw [List.length_cons] at hh
      omega
  | succ n ih =>
    rw [saturate]
    split
    · rename_i hx
      exact fixed_iff.mp hx
    · rename_i t hx
      obtain ⟨ht,_,hn⟩ := fresh hx
      have inside := allTargets (List.mem_map.mpr ⟨t,ht,rfl⟩)
      apply ih _ (List.nodup_cons.mpr ⟨hn,h⟩) (List.cons_subset.mpr ⟨inside,sub⟩)
      rw [List.length_cons]
      omega

theorem complete (rs : Catalog) (a : Nat) : Closed rs (reach rs a) := by
  unfold reach
  apply sufficient _ (a :: rs.map Prod.snd)
  · exact fun _ h => List.mem_cons_of_mem _ h
  · simp
  · simp
  · simp

theorem induction_rule (h : Reach rs a b) (P : Nat → Prop) (base : P a)
    (step : ∀ x y, (x,y) ∈ rs → P x → P y) : P b := by
  induction h with
  | seed => exact base
  | via _ rel ih => exact step _ _ rel ih

theorem reach_iff : b ∈ reach rs a ↔ Reach rs a b := by
  constructor
  · exact sound _ (known := [a]) (by simp [Reach.seed]) b
  · intro h
    exact induction_rule h (fun x => x ∈ reach rs a)
      (retained _ _ [a] (by simp)) (fun x y hxy => complete rs a (x,y) hxy)

theorem least (base : a ∈ known) (h : Closed rs known) : reach rs a ⊆ known := by
  intro b hb
  exact induction_rule (reach_iff.mp hb) (fun x => x ∈ known) base
    (fun x y hxy => h (x,y) hxy)

theorem fixed_point (rs : Catalog) (a n : Nat) : saturate rs n (reach rs a) = reach rs a := by
  cases n with
  | zero => rfl
  | succ n => simp [saturate,fixed_iff.mpr (complete rs a)]

theorem width_bound (rs : Catalog) (a : Nat) : (reach rs a).length ≤ rs.length + 1 := by
  have sub : reach rs a ⊆ a :: rs.map Prod.snd := by
    apply least (by simp)
    exact fun r hr _ => List.mem_cons_of_mem _ (List.mem_map.mpr ⟨r,hr,rfl⟩)
  have hn : (reach rs a).Nodup := no_repetition _ (by simp)
  simpa using hn.length_le_of_subset sub

theorem chain (h : Reach rs a b) (g : Reach rs b c) : Reach rs a c :=
  induction_rule g (Reach rs a) h (fun _ _ rel hx => .via hx rel)

theorem simulation (rules : ∀ r ∈ rs, Reach ss r.1 r.2) (h : Reach rs a b) :
    Reach ss a b :=
  induction_rule h (Reach ss a) .seed (fun x y rel hx => chain hx (rules (x,y) rel))

theorem direct {x y : Nat} (h : (x,y) ∈ rs) : Reach rs x y := .via .seed h

theorem redundant (h : Reach rs a b) (x y : Nat) :
    Reach ((a,b)::rs) x y ↔ Reach rs x y := by
  constructor
  · apply simulation
    intro r hr
    rcases List.mem_cons.mp hr with rfl | old
    · exact h
    · exact direct old
  · apply simulation
    exact fun r hr => direct (List.mem_cons_of_mem _ hr)

theorem reorder (h : rs.Perm ss) (a : Nat) : (reach rs a).Perm (reach ss a) := by
  apply (List.perm_ext_iff_of_nodup (no_repetition _ (by simp)) (no_repetition _ (by simp))).mpr
  intro t
  change t ∈ reach rs a ↔ t ∈ reach ss a
  rw [reach_iff,reach_iff]
  exact ⟨simulation (fun _ hx => direct (h.subset hx)),simulation (fun _ hx => direct (h.symm.subset hx))⟩

def closure (rs : Catalog) (x y : Nat) : Prop := y ∈ reach rs x

theorem closure_loses_direct (h : Reach rs a b) (fresh : (a,b) ∉ rs) :
    ¬ Contracts.Determines closure (fun s => (a,b) ∈ s) := by
  intro recover
  have eq : closure ((a,b)::rs) = closure rs := by
    funext x y
    apply propext
    unfold closure
    rw [reach_iff,reach_iff,redundant h]
  exact fresh ((recover _ _ eq).mp (List.mem_cons_self))

theorem no_direct_reader :
    ¬ ∃ read : (Nat → Nat → Prop) → Option Prop,
      ∀ rs, read (closure rs) = some ((1,3) ∈ rs) := by
  intro h
  have k : Reach [(1,2),(2,3)] 1 3 := Reach.via (direct (y := 2) (by decide)) (by decide)
  exact closure_loses_direct k (by decide) ((Contracts.factor_iff _ _).mpr h)

structure ScopedRule where
  scope : Scope
  rule : Rule
  deriving DecidableEq

def select (catalog : List ScopedRule) (scope : Scope) : Catalog :=
  (catalog.filter (fun x => x.scope == scope)).map ScopedRule.rule

def relabel (o : Observation) (target : Nat) : Observation :=
  {o with edge := {o.edge with target := target}}

def claims (catalog : List ScopedRule) (e : Evidence) : List Observation :=
  (observed e.rows).flatMap (fun x =>
    (reach (select catalog x.scope) x.edge.target).map (relabel x))

def enrich (catalog : List ScopedRule) (e : Evidence) : Evidence :=
  {e with rows := e.rows ++ (claims catalog e).map Row.inferred}

theorem claim_iff {catalog : List ScopedRule} {e : Evidence} {r : Observation} :
    r ∈ claims catalog e ↔ ∃ o ∈ observed e.rows, ∃ t,
    Reach (select catalog o.scope) o.edge.target t ∧ relabel o t = r := by
  simp only [claims,List.mem_flatMap,List.mem_map,reach_iff]

theorem grounded {catalog : List ScopedRule} {e : Evidence} {p : Plan} {r : Observation}
    (h : accept p e = true) (hr : r ∈ claims catalog e) :
    r.scope = p.scope ∧ r.run = p.run ∧ r.source = p.source ∧
    ∃ x ∈ p.edges, x.serial = r.edge.serial ∧ x.test = r.edge.test ∧
      Reach (select catalog p.scope) x.target r.edge.target ∧
      Events.Event.finish x.test .pass ∈ e.events := by
  obtain ⟨o,ho,t,reach,rfl⟩ := claim_iff.mp hr
  obtain ⟨x,hx,rfl⟩ := row_origin h ho
  obtain ⟨i,_,hk,_,finish⟩ := (endpoint_credit h ho).2.2
  exact ⟨rfl,rfl,rfl,x,hx,rfl,rfl,reach,hk ▸ finish⟩

theorem conservative (catalog : List ScopedRule) (p : Plan) (e : Evidence) :
    accept p (enrich catalog e) = accept p e :=
  TraceIdentity.derivation_invariant p e _

theorem claims_unchanged (catalog : List ScopedRule) (e : Evidence) :
    claims catalog (enrich catalog e) = claims catalog e := by
  have he : observed (enrich catalog e).rows = observed e.rows := by
    unfold enrich observed
    rw [List.filterMap_append,show ((claims catalog e).map Row.inferred).filterMap takeRecord = []
      from TraceIdentity.inference_empty _,List.append_nil]
  unfold claims
  rw [he]

theorem outside_frozen {p : Plan} {e : Evidence} {o : Observation} (h : o.edge.target ∉ p.approved)
    (hr : Row.recorded o ∈ e.rows) : accept p e = false := by
  apply Bool.eq_false_iff.mpr
  exact fun g => h (endpoint_credit g (member_iff.mpr hr)).1

example : reach [(1,2),(2,3),(3,1),(3,4),(1,2)] 1 = [4,3,2,1] := by decide +kernel
example : reach [(1,2),(2,3),(3,1)] 4 = [4] := by decide +kernel
example : select [⟨⟨1,6,1⟩,(1,2)⟩,⟨⟨1,7,1⟩,(2,3)⟩] ⟨1,7,1⟩ = [(2,3)] := by decide +kernel

end TraceOntology
