import Std
/- Reconstructed 23 December. A question factors through a view exactly when
   it is constant on each of the view's fibres. No executable choice is assumed. -/
namespace Contracts
variable {A B C D V : Type}
def Determines (q : A → B) (v : A → V) : Prop :=
  ∀ x y, q x = q y → v x = v y

theorem determines_refl (q : A → B) : Determines q q := fun _ _ h => h

theorem determines_trans {q : A → B} {u : A → C} {v : A → V}
    (hu : Determines q u) (hv : Determines u v) : Determines q v :=
  fun x y h => hv x y (hu x y h)

theorem joint_iff (q : A → B) (v : A → C) (w : A → D) :
    Determines q (fun a => (v a,w a)) ↔ Determines q v ∧ Determines q w := by
  constructor
  · intro h
    exact ⟨fun x y e => congrArg Prod.fst (h x y e),fun x y e => congrArg Prod.snd (h x y e)⟩
  · rintro ⟨h,g⟩ x y e
    exact Prod.ext (h x y e) (g x y e)

theorem factor_iff (q : A → B) (v : A → V) :
    Determines q v ↔ ∃ read : B → Option V, ∀ x, read (q x) = some (v x) := by
  classical
  constructor
  · intro h
    refine ⟨fun b => if k : ∃ a, q a = b then some (v (Classical.choose k)) else none, ?_⟩
    intro x
    have ex : ∃ a, q a = q x := ⟨x,rfl⟩
    simp only [dif_pos ex]
    exact congrArg some (h _ _ (Classical.choose_spec ex))
  · rintro ⟨f,h⟩ x y e
    apply Option.some.inj
    rw [← h, ← h, e]

theorem collapse_irreversible (q : A → B) (v : A → V) (x y : A)
    (e : q x = q y) (d : v x ≠ v y) (g : B → D) : ¬ Determines (g ∘ q) v :=
  fun h => d (h x y (congrArg g e))

theorem supplement_iff (q : A → B) (s : A → C) (v : A → V) :
    Determines (fun a => (q a,s a)) v ↔ ∀ x y, q x = q y → v x ≠ v y → s x ≠ s y := by
  constructor
  · exact fun h x y eq neq es => neq (h x y (Prod.ext eq es))
  · intro h x y e
    exact Classical.byContradiction fun ne =>
      h x y (congrArg Prod.fst e) ne (congrArg Prod.snd e)

structure View (D V : Type) where
  Carrier : Type
  observe : Carrier → D → V

structure Step (x y : View D V) where
  run : x.Carrier → Option y.Carrier
  scope : D → Prop
  sound : ∀ a b, run a = some b → ∀ d, scope d → x.observe a d = y.observe b d

inductive Route : View D V → View D V → Type 1 where
  | done {x} : Route x x
  | next {x y z} (step : Step x y) (rest : Route y z) : Route x z

variable {x y z : View D V}
def run : {x y : View D V} → Route x y → x.Carrier → Option y.Carrier
  | _,_,.done,a => some a
  | _,_,.next step rest,a => (step.run a).bind (run rest)

def support : {x y : View D V} → Route x y → D → Prop
  | _,_,.done,_ => True
  | _,_,.next step rest,d => step.scope d ∧ support rest d

def join : {x y : View D V} → Route x y → Route y z → Route x z
  | _,_,.done,s => s
  | _,_,.next step rest,s => .next step (join rest s)

theorem run_join (r : Route x y) (s : Route y z) (a : x.Carrier) :
    run (join r s) a = (run r a).bind (run s) := by
  induction r with
  | done => rfl
  | next step rest ih =>
    simp only [join,run]
    cases step.run a with
    | none => rfl
    | some b => exact ih s b

theorem support_join (r : Route x y) (s : Route y z) (d : D) :
    support (join r s) d ↔ support r d ∧ support s d := by
  induction r with
  | done => simp [join,support]
  | next step rest ih => simp [join,support,ih,and_assoc]

theorem path_sound (r : Route x y) (a : x.Carrier) (b : y.Carrier)
    (ok : run r a = some b) (d : D) (h : support r d) : x.observe a d = y.observe b d := by
  induction r with
  | done => cases Option.some.inj ok; rfl
  | next step rest ih =>
    simp only [run,Option.bind_eq_some_iff] at ok
    obtain ⟨c,sc,cb⟩ := ok
    exact (step.sound a c sc d h.1).trans (ih c b cb h.2)

def admitted (r : Route x y) (need : List D) (a : x.Carrier) (b : y.Carrier) : Prop :=
  need ≠ [] ∧ (∀ d ∈ need, support r d) ∧ run r a = some b

theorem end_to_end {r : Route x y} {need : List D} {a : x.Carrier} {b : y.Carrier}
    (h : admitted r need a b) : ∀ d ∈ need, x.observe a d = y.observe b d :=
  fun d hd => path_sound r a b h.2.2 d (h.2.1 d hd)

theorem path_independent {r : Route x y} {s : Route x z} {need : List D}
    {a : x.Carrier} {b : y.Carrier} {c : z.Carrier}
    (h : admitted r need a b) (g : admitted s need a c) :
    ∀ d ∈ need, y.observe b d = z.observe c d :=
  fun d hd => (end_to_end h d hd).symm.trans (end_to_end g d hd)

theorem no_recredit (r : Route x y) (s : Route y z) (d : D)
    (h : ¬ support r d) : ¬ support (join r s) d :=
  fun ok => h ((support_join r s d).mp ok).1

theorem failed_prefix (r : Route x y) (s : Route y z) (a : x.Carrier)
    (h : run r a = none) : run (join r s) a = none := by rw [run_join,h]; rfl

theorem total_on_plan (r : Route x y) (need : List D) (nonempty : need ≠ [])
    (cov : ∀ d ∈ need, support r d) (i : x.Carrier → Prop)
    (total : ∀ a, i a → ∃ b, run r a = some b) :
    ∀ a, i a → ∃ b, admitted r need a b ∧ ∀ d ∈ need, x.observe a d = y.observe b d := by
  intro a ha
  obtain ⟨b,hb⟩ := total a ha
  have ok : admitted r need a b := ⟨nonempty,cov,hb⟩
  exact ⟨b,ok,end_to_end ok⟩

abbrev Link := Nat × Nat
def switched (b : Bool) : List Link :=
  if b then [(1,3),(1,4),(2,3),(2,5)] else [(1,3),(1,5),(2,3),(2,4)]
def degrees (xs : List Link) :=
  ([1,2].map fun t => (xs.map Prod.fst).count t,
   [3,4,5].map fun r => (xs.map Prod.snd).count r)

theorem matched_degrees : degrees (switched true) = degrees (switched false) := by decide
theorem distinct_links : switched true ≠ switched false := by decide
theorem no_degree_reader : ¬ ∃ f : (List Nat × List Nat) → Option (List Link),
    ∀ a, f (degrees (switched a)) = some (switched a) := by
  intro h
  have det := (factor_iff (degrees ∘ switched) switched).mpr h
  exact distinct_links (det true false matched_degrees)

theorem lost_revision : ¬ Determines (fun key : Nat × Nat => key.1) Prod.snd :=
  fun h => (by decide : (6:Nat) ≠ 7) (h (17,6) (17,7) rfl)
end Contracts
