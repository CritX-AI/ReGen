import Std
/- Abstract chunking, preservation across inventory checks, and acknowledgement.
   Lists are arbitrary finite words, not traces verified against an operating system. -/
namespace Delivery
variable {A B : Type}

def pump (step : B → A → B) (initial : B) (chunks : List (List A)) :=
  chunks.foldl (fun s c => c.foldl step s) initial

theorem chunk_invariant (step : B → A → B) (s : B) (cs : List (List A)) :
    pump step s cs = cs.flatten.foldl step s := by
  induction cs generalizing s with
  | nil => rfl
  | cons c cs ih => simpa [pump,List.foldl_append] using ih (c.foldl step s)

theorem repartition (step : B → A → B) (s : B) (c d : List (List A))
    (h : c.flatten = d.flatten) : pump step s c = pump step s d := by
  rw [chunk_invariant,chunk_invariant,h]

theorem absorbs (step : B → A → B) (s : B) (h : ∀ a, step s a = s) (xs : List A) :
    xs.foldl step s = s := by
  induction xs with
  | nil => rfl
  | cons a xs ih => simp [h,ih]

theorem poisoned (step : B → A → B) (s bad : B) (h : ∀ a, step bad a = bad)
    (xs ys : List (List A)) (failed : pump step s xs = bad) :
    pump step s (xs ++ ys) = bad := by
  rw [chunk_invariant] at failed
  rw [chunk_invariant,List.flatten_append,List.foldl_append,failed,absorbs _ _ h]

abbrev Bytes := List Nat
inductive Msg where
  | part (offset : Nat) (bytes : Bytes)
  | finish
  deriving DecidableEq
inductive State where
  | active (data : Bytes)
  | done (data : Bytes)
  | poison
  deriving DecidableEq
def step (cap : Nat) : State → Msg → State
  | .active b,.part i a =>
      if i = b.length ∧ a ≠ [] ∧ b.length+a.length ≤ cap then .active (b++a) else .poison
  | .active b,.finish => .done b
  | _,_ => .poison

def safe (cap : Nat) : State → Prop
  | .active b | .done b => b.length ≤ cap
  | .poison => True

theorem safe_step {cap : Nat} {s : State} (h : safe cap s) (a : Msg) :
    safe cap (step cap s a) := by
  cases s with
  | poison | done => exact True.intro
  | active b =>
    cases a with
    | finish => exact h
    | part i data =>
      simp only [step]
      split
      · rename_i good
        change (b ++ data).length ≤ cap
        rw [List.length_append]
        exact good.2.2
      · exact True.intro

theorem bounded (cap : Nat) (s : State) (h : safe cap s) (xs : List Msg) :
    safe cap (xs.foldl (step cap) s) := by
  induction xs generalizing s with
  | nil => exact h
  | cons a xs ih => exact ih _ (safe_step h a)

theorem complete_bound {cap : Nat} {xs : List Msg} {b : Bytes}
    (h : xs.foldl (step cap) (.active []) = .done b) : b.length ≤ cap := by
  have g := bounded cap (.active []) (Nat.zero_le _) xs
  rw [h] at g
  exact g

theorem after_finish (cap : Nat) (b : Bytes) (a : Msg) (xs : List Msg) :
    (a::xs).foldl (step cap) (.done b) = .poison := by
  exact absorbs (step cap) .poison (fun _ => rfl) xs

theorem deliverable (cap : Nat) (b : Bytes) (h : b.length ≤ cap) :
    ∃ xs : List Msg, xs.foldl (step cap) (.active []) = .done b := by
  by_cases z : b = []
  · subst b; exact ⟨[.finish],rfl⟩
  · refine ⟨[.part 0 b,.finish],?_⟩
    simp [step,z,h]

def output : State → Option Bytes
  | .done b => some b
  | _ => none
theorem no_prefix_credit (b : Bytes) : output (.active b) = none := rfl
theorem no_poison_credit : output .poison = none := rfl

inductive Phase where
  | prior | staged | visible | synced | acknowledged
  deriving DecidableEq
def visible (old fresh : Bytes) : Phase → Bytes
  | .prior | .staged => old
  | _ => fresh
def acknowledged (p : Phase) := decide (p = .acknowledged)
theorem visible_insufficient (a b : Bytes) :
    visible a b .visible = visible a b .acknowledged ∧
    acknowledged .visible ≠ acknowledged .acknowledged := by exact ⟨rfl, by decide⟩
theorem ack_sees_new (a b : Bytes) (p : Phase) (h : acknowledged p = true) :
    visible a b p = b := by
  simp [acknowledged] at h
  subst p
  rfl

def preservation (plan actual : List (Nat × Bytes)) : Prop :=
  actual.Perm plan ∧ (plan.map Prod.fst).Nodup

theorem every_occurrence (plan actual : List (Nat × Bytes))
    (h : preservation plan actual) (x : Nat × Bytes) :
    actual.count x = plan.count x := h.left.count_eq x

theorem inventory_bound (plan actual : List (Nat × Bytes))
    (h : preservation plan actual) : actual.length = plan.length := h.left.length_eq

theorem disjoint_ids (plan actual : List (Nat × Bytes))
    (h : preservation plan actual) : (actual.map Prod.fst).Nodup :=
  (h.left.map Prod.fst).nodup_iff.mpr h.right

theorem length_insufficient :
    let a : List (Nat × Bytes) := [(7,[49])]
    let b : List (Nat × Bytes) := [(7,[48])]
    a.length = b.length ∧ ¬ preservation a b := by
  refine ⟨rfl,fun h => ?_⟩
  have k := every_occurrence _ _ h (7,[48])
  simp at k

example : step 0 (.active []) (.part 0 [0]) = .poison := by decide
example : step 1 (.active []) (.part 1 [0]) = .poison := by decide
example : step 1 (.active [0]) .finish = .done [0] := by decide
example : step 2 (.done [0]) .finish = .poison := by decide
end Delivery
