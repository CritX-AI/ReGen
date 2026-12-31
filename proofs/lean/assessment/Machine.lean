import Arithmetic
/- Mathematical source relation, partial evaluator and an independent stack
   machine. Operations check every intermediate. There is no floating fallback. -/
namespace Machine
open RecoveredNumbers
inductive Expr where
  | lit (v : Int)
  | bin (op : Op) (left right : Expr)
  deriving DecidableEq, Repr

inductive Meaning : Expr → Int → Prop where
  | lit {z} (lo : -9223372036854775808 ≤ z) (hi : z ≤ 18446744073709551615) :
      Meaning (.lit z) z
  | bin {a b x y op z} (l : Meaning a x) (r : Meaning b y) (rel : denotes op x y z) :
      Meaning (.bin op a b) z

def evaluate : Expr → Option Int
  | .lit v => bounded v
  | .bin op a b => (evaluate a).bind fun x => (evaluate b).bind fun y => eval op x y

theorem sound {e z} (h : evaluate e = some z) : Meaning e z := by
  induction e generalizing z with
  | lit v =>
    obtain ⟨rfl,a,b⟩ := (bounded_iff v z).mp h
    exact .lit a b
  | bin op a b l r =>
    simp only [evaluate,Option.bind_eq_some_iff] at h
    obtain ⟨x,hx,y,hy,f⟩ := h
    exact .bin (l hx) (r hy) ((eval_iff ..).mp f)

theorem complete {e z} (h : Meaning e z) : evaluate e = some z := by
  induction h with
  | lit lo hi => exact (bounded_iff ..).mpr ⟨rfl,lo,hi⟩
  | bin _ _ rel l r => simp only [evaluate,l,r,Option.bind_some]; exact (eval_iff ..).mpr rel

theorem semantic_iff {e z} : evaluate e = some z ↔ Meaning e z := ⟨sound,complete⟩

theorem deterministic {e x y} (hx : Meaning e x) (hy : Meaning e y) : x = y :=
  Option.some.inj ((complete hx).symm.trans (complete hy))

theorem domain {e z} (h : Meaning e z) : -9223372036854775808 ≤ z ∧ z ≤ 18446744073709551615 := by
  cases h with
  | lit lo hi => exact ⟨lo,hi⟩
  | bin _ _ rel => exact ⟨rel.1,rel.2.1⟩

inductive Inst where
  | push (v : Int)
  | apply (op : Op)
  deriving DecidableEq

def compile : Expr → List Inst
  | .lit v => [.push v]
  | .bin op a b => compile a ++ compile b ++ [.apply op]

def space : Expr → Nat
  | .lit _ => 1
  | .bin _ a b => max (space a) (space b + 1)

def run (cap : Nat) : List Inst → List Int → Option (List Int)
  | [], s => some s
  | (.push v)::is, s =>
      if s.length < cap then (bounded v).bind fun x => run cap is (x::s) else none
  | (.apply op)::is, y::x::s => (eval op x y).bind fun z => run cap is (z::s)
  | (.apply _)::_, _ => none

theorem positive_space (e : Expr) : 0 < space e := by
  cases e <;> simp [space] <;> omega

/- This refinement holds for arbitrary stack tails and continuations including
   failing ones. It characterizes insufficient capacity as well as success. -/
theorem continuation (e : Expr) (s : List Int) (tail : List Inst) (cap : Nat) :
    run cap (compile e ++ tail) s =
    if s.length + space e ≤ cap then (evaluate e).bind (fun z => run cap tail (z::s))
    else none := by
  induction e generalizing s tail with
  | lit z =>
    change run cap (.push z :: tail) s = if s.length + 1 ≤ cap then _ else _
    by_cases h : s.length < cap <;> simp [run,h,evaluate,show s.length+1 ≤ cap ↔ s.length < cap from Iff.rfl]
  | bin op a b l r =>
    change _ = if s.length + max (space a) (space b + 1) ≤ cap then _ else _
    simp only [compile,List.append_assoc,l,evaluate]
    by_cases ha : s.length + space a ≤ cap
    · rw [if_pos ha]
      cases evaluate a with
      | none => simp
      | some x =>
        simp only [Option.bind_some,r,List.length_cons]
        by_cases hb : s.length + 1 + space b ≤ cap
        · rw [if_pos hb,if_pos (by omega)]
          cases evaluate b <;> simp [run]
        · rw [if_neg hb,if_neg (by omega)]
    · rw [if_neg ha,if_neg (by omega)]

def execute (cap : Nat) (e : Expr) := run cap (compile e) []

theorem execution_iff {cap e z} :
    execute cap e = some [z] ↔ space e ≤ cap ∧ Meaning e z := by
  have h := continuation e [] [] cap
  simp only [List.append_nil,List.length_nil,Nat.zero_add,run] at h
  unfold execute
  rw [h,← semantic_iff]
  split <;> simp [*,Option.bind_eq_some_iff]

theorem exact_result {cap e s} (ok : execute cap e = some s) :
    ∃ z, s = [z] ∧ Meaning e z ∧ space e ≤ cap := by
  have h := continuation e [] [] cap
  simp only [List.append_nil,List.length_nil,Nat.zero_add,run] at h
  unfold execute at ok
  rw [h] at ok
  split at ok
  · obtain ⟨z,hz,hz2⟩ := Option.bind_eq_some_iff.mp ok
    exact ⟨z,(Option.some.inj hz2).symm,sound hz,by assumption⟩
  · contradiction

theorem refusal_iff {cap e} : execute cap e = none ↔ cap < space e ∨ ¬∃ z, Meaning e z := by
  constructor
  · intro no
    by_cases h : cap < space e
    · exact .inl h
    · right
      rintro ⟨z,f⟩
      rw [execution_iff.mpr ⟨by omega,f⟩] at no
      contradiction
  · intro h
    cases eq : execute cap e with
    | none => rfl
    | some s =>
      obtain ⟨z,_,rel,le⟩ := exact_result eq
      exact False.elim (h.elim (Nat.not_lt.mpr le) (fun f => f ⟨z,rel⟩))

theorem more_space {a b e s} (h : execute a e = some s) (le : a ≤ b) :
    execute b e = some s := by
  obtain ⟨z,rfl,rel,c⟩ := exact_result h
  exact execution_iff.mpr ⟨Nat.le_trans c le,rel⟩

theorem same_answer {a b e s t} (h : execute a e = some s) (g : execute b e = some t) :
    s = t := by
  obtain ⟨z,rfl,r,_⟩ := exact_result h
  obtain ⟨u,rfl,d,_⟩ := exact_result g
  rw [deterministic r d]

def page (cap : Nat) (e : Expr) (test : Int) (shown : Int) (bits : List Bool) :=
  decide (execute cap e = some [shown] ∧ bits = flags shown test)

theorem page_iff {cap e test shown bits} :
    page cap e test shown bits = true ↔
      space e ≤ cap ∧ Meaning e shown ∧ bits = flags shown test := by
  simp only [page,decide_eq_true_eq,execution_iff,and_assoc]

theorem page_unique {cap e test a b left right}
    (h : page cap e test a left = true) (g : page cap e test b right = true) :
    a = b ∧ left = right := by
  obtain ⟨_,x,hx⟩ := page_iff.mp h
  obtain ⟨_,y,hy⟩ := page_iff.mp g
  have eq := deterministic x y
  exact ⟨eq,by rw [hx,hy,eq]⟩

def case975 := Expr.bin .add (.lit 9223372036854775809) (.lit (-9223372036854775808))
theorem observed_failure (cap : Nat) : page cap case975 1 0 [false,true,true,true,false,false] = false := by
  cases h : page cap case975 1 0 [false,true,true,true,false,false] with
  | false => rfl
  | true =>
    have bad : evaluate case975 = some 0 := complete (page_iff.mp h).2.1
    have right : evaluate case975 = some 1 := by decide +kernel
    rw [right] at bad
    contradiction

theorem corrected_page :
    page 2 case975 1 1 [true,false,false,true,false,true] = true := by decide +kernel

example : execute 2 (.bin .sub (.lit 2) (.lit 5)) = some [-3] := by decide +kernel
example : execute 1 case975 = none := by decide +kernel
example : execute 8 (.bin .sub (.bin .add (.lit 18446744073709551615) (.lit 1)) (.lit 1)) = none :=
  by decide +kernel
example : execute 3 (.bin .div (.lit 7) (.lit 2)) = none := by decide +kernel
/- Arbitrary bytecode. The compiler simulation only tests generated operands.
   A separate checker must also cover malformed code at the input boundary. -/
def shape (cap : Nat) : List Inst → Nat → Option Nat
  | [], n => some n
  | .push _ :: is, n => if n < cap then shape cap is (n+1) else none
  | .apply _ :: is, n+2 => shape cap is (n+1)
  | .apply _ :: _, _ => none

theorem structural {cap program s out} (h : run cap program s = some out) :
    shape cap program s.length = some out.length := by
  induction program generalizing s with
  | nil => cases h; rfl
  | cons i is ih =>
    cases i with
    | push x =>
      rw [run] at h
      split at h
      · rename_i fits
        obtain ⟨z,_,go⟩ := Option.bind_eq_some_iff.mp h
        rw [shape,if_pos fits]
        exact ih go
      · contradiction
    | apply op =>
      match s with
      | [] => contradiction
      | [_] => contradiction
      | _::_::s =>
        rw [run] at h
        obtain ⟨z,_,go⟩ := Option.bind_eq_some_iff.mp h
        exact ih go

theorem malformed {cap program s} (bad : shape cap program s.length = none) :
    run cap program s = none := by
  cases h : run cap program s with
  | none => rfl
  | some out =>
    rw [structural h] at bad
    contradiction

theorem bounded_shape {cap program n m} (h : shape cap program n = some m)
    (start : n ≤ cap) : m ≤ cap := by
  induction program generalizing n with
  | nil => cases h; exact start
  | cons i is ih =>
    cases i with
    | push x =>
      rw [shape] at h
      split at h
      · exact ih h (by omega)
      · contradiction
    | apply op =>
      match n with
      | 0 | 1 => contradiction
      | k+2 => exact ih (n:=k+1) h (by omega)

theorem final_bound {cap program s out} (h : run cap program s = some out)
    (start : s.length ≤ cap) : out.length ≤ cap :=
  bounded_shape (structural h) start

theorem underflow {cap : Nat} (op : Op) (tail : List Inst) (s : List Int) (small : s.length < 2) :
    run cap (.apply op::tail) s = none := by
  apply malformed
  match s with
  | [] | [_] => rfl
  | _::_::_ => simp at small; omega

end Machine
