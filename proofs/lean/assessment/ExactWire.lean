import ExactRound
/- A decimal token grammar over ASCII code units. Terminal byte sequences
   must be fully consumed. A separate bounded policy precedes evaluation. -/
namespace ExactWire
open Exact ExactRound

abbrev Bytes := List Nat
def digit (c : Nat) : Bool := decide (48 ≤ c ∧ c ≤ 57)
def digits (xs : Bytes) : Bool := decide (xs ≠ []) && xs.all digit

def expBody : Bytes → Bytes
  | 43::xs | 45::xs => xs
  | xs => xs

def exponentOK : Bytes → Bool
  | [] => true
  | e::xs => decide (e = 69 ∨ e = 101) && digits (expBody xs)

structure Token where
  neg : Bool
  whole : Bytes
  part : Bytes
  expo : Bytes
  deriving DecidableEq

def well (t : Token) :=
  digits t.whole && decide (t.whole.head? ≠ some 48 ∨ t.whole = [48]) &&
  t.part.all digit && exponentOK t.expo

def tailBytes (part expo : Bytes) :=
  if part = [] then expo else 46 :: (part ++ expo)

def render (t : Token) :=
  (if t.neg then [45] else []) ++ (t.whole ++ tailBytes t.part t.expo)

def splitTail : Bytes → Bytes × Bytes
  | 46::xs => (xs.takeWhile digit,xs.dropWhile digit)
  | rest => ([],rest)

def splitBody (neg : Bool) (xs : Bytes) : Token :=
  let rest := splitTail (xs.dropWhile digit)
  ⟨neg,xs.takeWhile digit,rest.1,rest.2⟩

def splitToken : Bytes → Token
  | 45::xs => splitBody true xs
  | xs => splitBody false xs

def parse (xs : Bytes) : Option Token :=
  let t := splitToken xs
  if well t && decide (render t = xs) then some t else none

theorem exponent_split {es : Bytes} (h : exponentOK es = true) :
    es.takeWhile digit = [] ∧ es.dropWhile digit = es ∧ splitTail es = ([],es) := by
  cases es with
  | nil => exact ⟨rfl,rfl,rfl⟩
  | cons e xs =>
    simp only [exponentOK, Bool.and_eq_true, decide_eq_true_eq] at h
    rcases h.1 with rfl|rfl <;> exact ⟨rfl,rfl,rfl⟩

theorem tail_split {ps es : Bytes} (p : ps.all digit = true) (h : exponentOK es = true) :
    (tailBytes ps es).takeWhile digit = [] ∧
    (tailBytes ps es).dropWhile digit = tailBytes ps es ∧
    splitTail (tailBytes ps es) = (ps, es) := by
  by_cases z : ps = []
  · subst ps
    exact exponent_split h
  · have g := List.all_eq_true.mp p
    have e := exponent_split h
    rw [tailBytes,if_neg z]
    refine ⟨rfl,rfl,?_⟩
    change ((ps ++ es).takeWhile digit,(ps ++ es).dropWhile digit) = (ps,es)
    rw [List.takeWhile_append_of_pos g,List.dropWhile_append_of_pos g,e.1,e.2.1,List.append_nil]

theorem body_split (t : Token) (h : well t = true) :
    splitBody t.neg (t.whole ++ tailBytes t.part t.expo) = t := by
  simp only [well,digits,Bool.and_eq_true] at h
  have g := List.all_eq_true.mp h.1.1.1.2
  obtain ⟨a,b,c⟩ := tail_split h.1.2 h.2
  simp only [splitBody,List.takeWhile_append_of_pos g,List.dropWhile_append_of_pos g,
    a,b,c,List.append_nil]

theorem split_render (t : Token) (h : well t = true) : splitToken (render t) = t := by
  have s := body_split t h
  obtain ⟨neg,ws,ps,es⟩ := t
  cases neg with
  | true => exact s
  | false =>
    cases ws with
    | nil => simp [well,digits] at h
    | cons w xs =>
      have ne : w ≠ 45 := by
        intro e
        subst w
        simp [well,digits,digit] at h
      simpa [render,splitToken,ne] using s

theorem parse_render (t : Token) (h : well t = true) : parse (render t) = some t := by
  simp [parse,split_render t h,h]

theorem parse_iff (xs : Bytes) (t : Token) :
    parse xs = some t ↔ well t = true ∧ render t = xs := by
  constructor
  · simp only [parse]
    split
    · rename_i h
      intro e
      cases Option.some.inj e
      simpa using h
    · intro h
      contradiction
  · rintro ⟨h,rfl⟩
    exact parse_render t h

theorem parse_reject_iff (xs : Bytes) :
    parse xs = none ↔ ¬ ∃ t, well t = true ∧ render t = xs := by
  simp only [← parse_iff]
  cases parse xs <;> simp

theorem render_inj {a b : Token} (ha : well a = true) (hb : well b = true)
    (e : render a = render b) : a = b := by
  have h := congrArg parse e
  rw [parse_render a ha,parse_render b hb] at h
  exact Option.some.inj h

def accum (n c : Nat) := n*10 + (c-48)
def numeral (xs : Bytes) := xs.foldl accum 0

theorem numeral_acc (xs : Bytes) (n : Nat) :
    xs.foldl accum n = n * 10^xs.length + numeral xs := by
  induction xs generalizing n with
  | nil => simp [numeral]
  | cons a xs ih =>
    change xs.foldl accum (accum n a) = n * 10^(xs.length+1) + xs.foldl accum (accum 0 a)
    rw [ih,ih (accum 0 a),Nat.pow_succ]
    simp only [accum,Nat.zero_mul,Nat.zero_add,Nat.add_mul]
    rw [Nat.mul_assoc n,Nat.mul_comm 10 (10^xs.length),Nat.add_assoc]

theorem numeral_append (xs ys : Bytes) :
    numeral (xs++ys) = numeral xs * 10^ys.length + numeral ys := by
  unfold numeral
  rw [List.foldl_append]
  exact numeral_acc ys _

theorem numeral_bound {xs : Bytes} (h : xs.all digit = true) :
    numeral xs < 10^xs.length := by
  induction xs with
  | nil => exact Nat.zero_lt_one
  | cons a xs ih =>
    simp only [List.all_cons,Bool.and_eq_true,digit,decide_eq_true_eq] at h
    have bound := ih h.2
    have hd : a-48 ≤ 9 := by omega
    have step := Nat.mul_le_mul_right (10^xs.length) hd
    change xs.foldl accum (accum 0 a) < 10^(xs.length+1)
    rw [numeral_acc, Nat.pow_succ]
    simp only [accum, Nat.zero_mul, Nat.zero_add]
    omega

def power (t : Token) := numeral (expBody t.expo.tail)
def downward (t : Token) := decide (t.expo.tail.head? = some 45)
def coefficient (t : Token) := numeral (t.whole ++ t.part)
def places (t : Token) := t.part.length + (if downward t then power t else 0)
def multiplier (t : Token) := if downward t then 0 else power t
def value (t : Token) :=
  decimal (signed t.neg (coefficient t * 10^(multiplier t))) (places t)
def integral (t : Token) : Bool := decide (t.part = [] ∧ t.expo = [])

def readToken (xs : Bytes) : Option Token := do
  if xs.length > 80 then none else
    let t ← parse xs
    if power t ≤ 1024 then some t else none

theorem read_iff (xs : Bytes) (t : Token) : readToken xs = some t ↔
    xs.length ≤ 80 ∧ well t = true ∧ render t = xs ∧ power t ≤ 1024 := by
  unfold readToken
  by_cases h : xs.length > 80
  · simp [h,Nat.not_le.mpr h]
  · have g := Nat.le_of_not_lt h
    simp only [if_neg h,g,true_and]
    rw [← and_assoc,← parse_iff]
    cases parse xs with
    | none => simp
    | some a =>
      by_cases k : power a ≤ 1024
      · simp [k]
        intro e
        rw [← e]
        exact k
      · simp [k]
        intro e
        rw [← e]
        exact Nat.lt_of_not_ge k

theorem digits_length (t : Token) :
    t.whole.length + t.part.length ≤ (render t).length := by
  unfold render tailBytes
  split <;> split <;> simp_all <;> omega

set_option exponentiation.threshold 1200 in
theorem resource_bound {xs : Bytes} {t : Token} (h : readToken xs = some t) :
    (value t).n.natAbs < 10^1104 ∧ (value t).d ≤ 10^1104 := by
  obtain ⟨len,good,e,p⟩ := (read_iff _ _).mp h
  have l := digits_length t
  rw [e] at l
  simp only [well,digits,Bool.and_eq_true] at good
  have g : (t.whole ++ t.part).all digit = true := by
    simp [good.1.1.1.2,good.1.2]
  have c := numeral_bound g
  simp only [value,decimal,signed_abs]
  constructor
  · have hm : multiplier t ≤ power t := by unfold multiplier; split <;> omega
    apply Nat.lt_of_lt_of_le (Nat.mul_lt_mul_of_pos_right c (Nat.pow_pos (by decide)))
    rw [← Nat.pow_add,List.length_append]
    exact Nat.pow_le_pow_right (by decide) (by omega)
  · apply Nat.pow_le_pow_right (by decide)
    unfold places
    split <;> omega

theorem integer_value {t : Token} (h : integral t = true) :
    (value t).n = signed t.neg (numeral t.whole) ∧ (value t).d = 1 := by
  simp only [integral,decide_eq_true_eq] at h
  simp [value,decimal,places,coefficient,downward,multiplier,power,h.1,h.2,expBody,numeral]

theorem decimal_same (t : Token) :
    same (value t) (decimal (signed t.neg
      ((numeral t.whole * 10^t.part.length + numeral t.part) * 10^(multiplier t))) (places t)) := by
  rw [← numeral_append]
  exact same_refl _

end ExactWire
