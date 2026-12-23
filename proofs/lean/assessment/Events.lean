import Std
/- Restored edition. A new, executable model of keyed test histories.
   Key and outcome are observations, not authenticity assertions. -/
namespace Events

structure Key where
  run : Nat
  shard : Nat
  test : Nat
  attempt : Nat
  deriving DecidableEq, Repr

structure Item where
  key : Key
  parent : Option Key
  depth : Nat
  deriving DecidableEq, Repr

inductive Verdict where
  | pass | fail | absent | unknown
  deriving DecidableEq, Repr

inductive Token where
  | start (k : Key) (parent : Option Key)
  | finish (k : Key)
  deriving DecidableEq, Repr

inductive Event where
  | start (k : Key) (parent : Option Key)
  | finish (k : Key) (result : Verdict)
  deriving DecidableEq, Repr

def project : Event → Token
  | .start k parent => .start k parent
  | .finish k _ => .finish k

def good : Event → Bool
  | .start .. => true
  | .finish _ r => decide (r = .pass)

def label (r : Verdict) : Token → Event
  | .start k parent => .start k parent
  | .finish k => .finish k r

def planTokens (p : List Item) : List Token :=
  (p.map fun i => Token.start i.key i.parent) ++
  (p.map fun i => Token.finish i.key)

def ranked (p : List Item) (i : Item) : Bool :=
  match i.parent with
  | none => decide (i.depth = 0)
  | some k => p.any fun a => decide (a.key = k ∧ i.depth = a.depth + 1)

def forest (p : List Item) : Bool :=
  decide (p ≠ []) && decide (p.map Item.key).Nodup && p.all (ranked p)

def closed (p : List Item) (es : List Event) : Bool :=
  forest p && (es.map project).isPerm (planTokens p)

def credit (p : List Item) (es : List Event) : Bool :=
  closed p es && es.all good

variable {p : List Item} {es fs : List Event} {i j : Item}

theorem forest_iff : forest p = true ↔
    p ≠ [] ∧ (p.map Item.key).Nodup ∧ ∀ x ∈ p, ranked p x = true := by
  simp [forest, and_assoc, List.all_eq_true]

theorem unique_item (h : forest p = true) (hi : i ∈ p) (hj : j ∈ p)
    (e : i.key = j.key) : i = j := by
  have hn := (forest_iff.mp h).2.1
  unfold List.Nodup at hn
  rw [List.pairwise_map] at hn
  let R : Item → Item → Prop := fun a b => a.key = b.key → a = b
  have h₁ : p.Pairwise R := hn.imp (fun ne eq => False.elim (ne eq))
  have h₂ : p.Pairwise (flip R) := hn.imp (fun ne eq => False.elim (ne eq.symm))
  exact List.Pairwise.forall_of_forall_of_flip (fun _ _ _ => rfl) h₁ h₂ hi hj e

theorem parent_exists (h : forest p = true) (hi : i ∈ p)
    {k : Key} (hk : i.parent = some k) :
    ∃ a ∈ p, a.key = k ∧ i.depth = a.depth + 1 := by
  have hr := (forest_iff.mp h).2.2 i hi
  simpa [ranked, hk, List.any_eq_true] using hr

theorem root_depth (h : forest p = true) (hi : i ∈ p)
    (hk : i.parent = none) : i.depth = 0 := by
  have hr := (forest_iff.mp h).2.2 i hi
  simpa [ranked, hk] using hr

def Parent (plan : List Item) (a b : Item) : Prop :=
  a ∈ plan ∧ b ∈ plan ∧ a.parent = some b.key

inductive Path (plan : List Item) : Item → Item → Nat → Prop where
  | here {a} : a ∈ plan → Path plan a a 0
  | step {a b c n} : Parent plan a b → Path plan b c n → Path plan a c (n+1)

theorem parent_depth (h : forest p = true) (e : Parent p i j) :
    i.depth = j.depth + 1 := by
  obtain ⟨a, ha, hk, hd⟩ := parent_exists h e.1 e.2.2
  rw [unique_item h ha e.2.1 hk] at hd
  exact hd

theorem descending (h : forest p = true) {n : Nat} (path : Path p i j n) :
    i.depth = j.depth + n := by
  induction path with
  | here _ => simp
  | step e _ ih => rw [parent_depth h e, ih, Nat.add_assoc]

theorem acyclic (h : forest p = true) {n : Nat} (hn : 0 < n) :
    ¬ Path p i i n := by
  intro path
  have := descending h path
  omega

theorem grounded (h : forest p = true) (hi : i ∈ p) :
    ∃ r ∈ p, r.parent = none ∧ Path p i r i.depth := by
  suffices ∀ n : Nat, ∀ a ∈ p, a.depth = n →
      ∃ r ∈ p, r.parent = none ∧ Path p a r n from this _ i hi rfl
  intro n
  induction n with
  | zero =>
    intro a ha hd
    cases hp : a.parent with
    | none => exact ⟨a, ha, hp, .here ha⟩
    | some k =>
      obtain ⟨b, _, _, hb⟩ := parent_exists h ha hp
      omega
  | succ n ih =>
    intro a ha hd
    cases hp : a.parent with
    | none =>
      have := root_depth h ha hp
      omega
    | some k =>
      obtain ⟨b, hb, hk, hdep⟩ := parent_exists h ha hp
      obtain ⟨r, hr, hroot, tail⟩ := ih b hb (by omega)
      exact ⟨r, hr, hroot, .step ⟨ha,hb,by rw [hp,hk]⟩ tail⟩

theorem closed_perm : closed p es = true ↔
    forest p = true ∧ (es.map project).Perm (planTokens p) := by
  simp [closed, List.isPerm_iff]

theorem closed_iff : closed p es = true ↔
    forest p = true ∧ ∀ t, (es.map project).count t = (planTokens p).count t := by
  rw [closed_perm, List.perm_iff_count]

theorem length_exact (hc : closed p es = true) : es.length = p.length * 2 := by
  have hh := (closed_perm.mp hc).2.length_eq
  simpa [planTokens, Nat.mul_two] using hh

theorem plan_unique (h : forest p = true) : (planTokens p).Nodup := by
  have hn := (forest_iff.mp h).2.1
  unfold List.Nodup at hn
  rw [List.pairwise_map] at hn
  apply List.nodup_append.mpr
  refine ⟨?_, ?_, ?_⟩
  · unfold List.Nodup
    rw [List.pairwise_map]
    exact hn.imp (fun ne eq => ne (Token.start.inj eq).1)
  · unfold List.Nodup
    rw [List.pairwise_map]
    exact hn.imp (fun ne eq => ne (Token.finish.inj eq))
  · intro x hx y hy
    obtain ⟨a, _, rfl⟩ := List.mem_map.mp hx
    obtain ⟨b, _, rfl⟩ := List.mem_map.mp hy
    simp

theorem count_once {xs : List Token} (hn : xs.Nodup) {x : Token} (hx : x ∈ xs) :
    xs.count x = 1 := by
  induction xs with
  | nil => simp at hx
  | cons a xs ih =>
    obtain ⟨ha, hp⟩ := List.nodup_cons.mp hn
    by_cases h : a = x
    · subst a
      rw [List.count_cons_self, List.count_eq_zero_of_not_mem ha]
    · rw [List.count_cons_of_ne h]
      exact ih hp ((List.mem_cons.mp hx).resolve_left (Ne.symm h))

theorem paired_once (hc : closed p es = true) (hi : i ∈ p) :
    (es.map project).count (.start i.key i.parent) = 1 ∧
    (es.map project).count (.finish i.key) = 1 := by
  obtain ⟨h,hh⟩ := closed_iff.mp hc
  rw [hh, hh]
  constructor
  · exact count_once (plan_unique h) (List.mem_append.mpr (.inl (List.mem_map.mpr ⟨i,hi,rfl⟩)))
  · exact count_once (plan_unique h) (List.mem_append.mpr (.inr (List.mem_map.mpr ⟨i,hi,rfl⟩)))

theorem planned_start (hc : closed p es = true) {k : Key} {par : Option Key}
    (hx : Event.start k par ∈ es) :
    ∃ a ∈ p, a.key = k ∧ a.parent = par := by
  have hy : Token.start k par ∈ planTokens p :=
    (closed_perm.mp hc).2.subset (List.mem_map.mpr ⟨_, hx, rfl⟩)
  simpa [planTokens] using hy

theorem parent_identity (hc : closed p es = true) (hi : i ∈ p)
    {par : Option Key} (hx : Event.start i.key par ∈ es) : par = i.parent := by
  obtain ⟨a,ha,hk,hp⟩ := planned_start hc hx
  rw [unique_item (closed_perm.mp hc).1 ha hi hk] at hp
  exact hp.symm

theorem planned_finish (hc : closed p es = true) {k : Key} {v : Verdict}
    (hx : Event.finish k v ∈ es) : ∃ a ∈ p, a.key = k := by
  have hy : Token.finish k ∈ planTokens p :=
    (closed_perm.mp hc).2.subset (List.mem_map.mpr ⟨_, hx, rfl⟩)
  simpa [planTokens] using hy

theorem no_extra (hc : closed p es = true) (e : Event) : closed p (e::es) = false := by
  apply Bool.eq_false_iff.mpr
  intro hx
  have a := length_exact hc
  have b := length_exact hx
  rw [List.length_cons] at b
  omega

theorem reorder (perm : es.Perm fs) : closed p es = closed p fs := by
  apply Bool.eq_iff_iff.mpr
  rw [closed_perm, closed_perm]
  exact and_congr_right (fun _ => ⟨(perm.map project).symm.trans, (perm.map project).trans⟩)

theorem credit_reorder (perm : es.Perm fs) : credit p es = credit p fs := by
  unfold credit
  rw [reorder perm, perm.all_eq]

theorem positive_finish (h : credit p es = true) {k : Key} {v : Verdict}
    (hx : Event.finish k v ∈ es) : v = .pass := by
  have hy := List.all_eq_true.mp (Bool.and_eq_true_iff.mp h).2 _ hx
  simpa [good] using hy

theorem credit_iff : credit p es = true ↔
    closed p es = true ∧ ∀ k v, Event.finish k v ∈ es → v = .pass := by
  constructor
  · intro h
    exact ⟨(Bool.and_eq_true_iff.mp h).1,fun _ _ => positive_finish h⟩
  · rintro ⟨hc,h⟩
    apply Bool.and_eq_true_iff.mpr
    refine ⟨hc,List.all_eq_true.mpr ?_⟩
    intro e he
    cases e with
    | start => rfl
    | finish k r => simpa [good] using h k r he

def run (p : List Item) (v : Verdict) := (planTokens p).map (label v)

theorem erased_run (v : Verdict) : (run p v).map project = planTokens p := by
  rw [run,List.map_map]
  apply Eq.trans _ (List.map_id' _)
  exact List.map_congr_left (by intro t _; cases t <;> rfl)

theorem run_closed (h : forest p = true) (v : Verdict) :
    closed p (run p v) = true :=
  closed_perm.mpr ⟨h,by rw [erased_run]⟩

theorem productive (h : forest p = true) : credit p (run p .pass) = true := by
  apply Bool.and_eq_true_iff.mpr
  refine ⟨run_closed h _, List.all_eq_true.mpr ?_⟩
  intro e he
  obtain ⟨t, _, rfl⟩ := List.mem_map.mp he
  cases t <;> rfl

theorem structure_insufficient (h : forest p = true) {v : Verdict} (hv : v ≠ .pass) :
    closed p (run p v) = true ∧ credit p (run p v) = false := by
  refine ⟨run_closed h _, Bool.eq_false_iff.mpr ?_⟩
  intro hyes
  obtain ⟨a,ha⟩ := List.exists_mem_of_ne_nil _ (forest_iff.mp h).1
  apply hv
  apply positive_finish hyes (k := a.key)
  exact List.mem_map.mpr ⟨.finish a.key, List.mem_append.mpr (.inr (List.mem_map.mpr ⟨a,ha,rfl⟩)),rfl⟩

theorem exact_reconstruction : credit p es = true ↔
    forest p = true ∧ es.Perm (run p .pass) := by
  constructor
  · intro h
    obtain ⟨hp,he⟩ := closed_perm.mp (credit_iff.mp h).1
    have same : (es.map project).map (label .pass) = es := by
      rw [List.map_map]
      apply Eq.trans _ (List.map_id' _)
      apply List.map_congr_left
      intro e hx
      cases e with
      | start => rfl
      | finish k v =>
        have := positive_finish h hx
        subst v
        rfl
    exact ⟨hp, same ▸ (he.map (label .pass))⟩
  · rintro ⟨hp,he⟩
    rw [credit_reorder he]
    exact productive hp

theorem no_shape_classifier (hp : forest p = true) (classify : List Token → Bool) :
    ¬ ∀ xs : List Event, classify (xs.map project) = credit p xs := by
  intro agrees
  have yes := agrees (run p .pass)
  have no := agrees (run p .absent)
  rw [erased_run, productive hp] at yes
  rw [erased_run, (structure_insufficient hp (v := .absent) (by decide)).2, yes] at no
  contradiction

theorem positive_member (h : credit p es = true) (hi : i ∈ p) :
    Event.start i.key i.parent ∈ es ∧ Event.finish i.key .pass ∈ es := by
  have admit := (exact_reconstruction.mp h).2.symm
  constructor
  · apply admit.subset
    exact List.mem_map.mpr ⟨.start i.key i.parent,
      List.mem_append.mpr (.inl (List.mem_map.mpr ⟨i,hi,rfl⟩)),rfl⟩
  · apply admit.subset
    exact List.mem_map.mpr ⟨.finish i.key,
      List.mem_append.mpr (.inr (List.mem_map.mpr ⟨i,hi,rfl⟩)),rfl⟩

theorem prefix_incomplete (hc : closed p (es ++ fs) = true) (hne : fs ≠ []) :
    closed p es = false := by
  apply Bool.eq_false_iff.mpr
  intro he
  have total := length_exact hc
  have part := length_exact he
  have nf : 0 < fs.length := List.length_pos_iff.mpr hne
  rw [List.length_append] at total
  omega

theorem outside_key {k : Key} (foreign : k ∉ p.map Item.key) {v : Verdict}
    (seen : Event.finish k v ∈ es) : closed p es = false := by
  apply Bool.eq_false_iff.mpr
  intro hc
  obtain ⟨a, ha, hk⟩ := planned_finish hc seen
  exact foreign (List.mem_map.mpr ⟨a,ha,hk⟩)

def root : Key := ⟨42,0,1,0⟩
def test : Key := ⟨42,0,2,0⟩
def plan : List Item := [⟨root, none, 0⟩, ⟨test, some root, 1⟩]

example : credit plan [.finish test .pass, .finish root .pass,
    .start test (some root), .start root none] = true := by decide +kernel

example : closed plan [.finish test .absent, .finish root .pass,
    .start test (some root), .start root none] = true := by decide +kernel

example : credit plan [.finish test .absent, .finish root .pass,
    .start test (some root), .start root none] = false := by decide +kernel

example : closed plan [.start root none, .finish root .pass, .start test none,
    .finish test .pass] = false := by decide +kernel

example : closed plan [.start root none, .start test (some root),
    .finish root .pass, .finish root .pass] = false := by decide +kernel

example : closed plan [.start root none, .start test (some root),
    .finish root .pass, .finish { test with attempt := 1 } .pass] = false := by decide +kernel

example : forest [⟨root,some test,1⟩,⟨test,some root,2⟩] = false := by decide +kernel
example : forest [⟨root,none,0⟩,⟨root,none,0⟩] = false := by decide +kernel
example : forest [⟨test,some root,1⟩] = false := by decide +kernel
example : credit [] [] = false := by decide +kernel

end Events
