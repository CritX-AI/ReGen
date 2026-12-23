import Exact
/- Verified rounding to the nearest binary64 magnitude, ties to even.
   Index 2047 * 2^52 is a virtual successor of the largest finite value.
   It represents the overflow decision, not a decoded infinity. -/
namespace ExactRound
open Exact

def limit : Nat := 9218868437227405312
def index (w : Nat) : Nat := w % 9223372036854775808
def ticks (i : Nat) := units (i / 4503599627370496) (i % 4503599627370496)
def point (x : Q) (i : Nat) := ticks i * x.d
def gap (x : Q) (i : Nat) :=
  (scaled x - point x i) + (point x i - scaled x)

theorem index_lt {w : Nat} (h : valid w) : index w < limit := by
  unfold valid exp at h
  unfold index limit
  omega

theorem ticks_index (w : Nat) : ticks (index w) = units (exp w) (frac w) := by
  unfold ticks index exp frac
  congr 1 <;> omega

theorem ticks_zero : ticks 0 = 0 := rfl
theorem ticks_limit : ticks limit = 2^2098 := by decide +kernel

theorem successive (i : Nat) :
    ticks (i+1) = ticks i + 2^(i / 4503599627370496 - 1) := by
  unfold ticks
  by_cases h : i % 4503599627370496 = 4503599627370495
  · have a : (i+1) / 4503599627370496 = i / 4503599627370496 + 1 := by omega
    have b : (i+1) % 4503599627370496 = 0 := by omega
    rw [a,b,h]
    generalize i / 4503599627370496 = e
    cases e with
    | zero => rfl
    | succ k =>
      simp only [units, Nat.succ_ne_zero, if_false, Nat.add_zero, Nat.add_one_sub_one]
      rw [Nat.pow_succ 2 k]
      omega
  · have a : (i+1) / 4503599627370496 = i / 4503599627370496 := by omega
    have b : (i+1) % 4503599627370496 = i % 4503599627370496 + 1 := by omega
    rw [a,b]
    unfold units
    split
    · rename_i e; rw [e]
    · rw [← Nat.add_assoc, Nat.succ_mul]

theorem ticks_strict {i j : Nat} (h : i < j) : ticks i < ticks j := by
  obtain ⟨k,rfl⟩ := Nat.le.dest h
  clear h
  induction k with
  | zero =>
    rw [Nat.add_zero,successive]
    exact Nat.lt_add_of_pos_right (Nat.two_pow_pos _)
  | succ k ih =>
    rw [← Nat.add_assoc,successive]
    exact Nat.lt_trans ih (Nat.lt_add_of_pos_right (Nat.two_pow_pos _))

theorem point_strict (x : Q) {i j : Nat} (h : i < j) : point x i < point x j :=
  Nat.mul_lt_mul_of_pos_right (ticks_strict h) x.pos

theorem gap_zero (x : Q) (i : Nat) : gap x i = 0 ↔ scaled x = point x i := by
  unfold gap
  omega

def leftWins (x : Q) (i : Nat) : Bool :=
  decide (gap x i < gap x (i+1) ∨ (gap x i = gap x (i+1) ∧ i % 2 = 0))

def cell (x : Q) (i : Nat) : Bool :=
  decide (i ≤ limit) && (decide (i = 0) || !(leftWins x (i-1))) &&
    (decide (i = limit) || leftWins x i)

def Nearest (x : Q) (i : Nat) : Prop :=
  i ≤ limit ∧ ∀ j, j ≤ limit → i ≠ j →
    gap x i ≤ gap x j ∧ (gap x i = gap x j → i % 2 = 0)

theorem midpoint (x : Q) (i : Nat) :
    leftWins x i = true ↔
    2 * scaled x < point x i + point x (i+1) ∨
    (2 * scaled x = point x i + point x (i+1) ∧ i % 2 = 0) := by
  have := point_strict x (j := i+1) (Nat.lt_succ_self i)
  simp only [leftWins,decide_eq_true_eq]
  unfold gap
  omega

theorem cell_iff (x : Q) (i : Nat) :
    cell x i = true ↔ i ≤ limit ∧ (i = 0 ∨ leftWins x (i-1) = false) ∧
      (i = limit ∨ leftWins x i = true) := by
  simp [cell, and_assoc]

theorem strict_left {x : Q} {i j : Nat} (h : cell x i = true)
    (hj : j+1 < i) : gap x i < gap x j := by
  have a := (cell_iff _ _).mp h
  have b := a.2.1.resolve_left (by omega)
  have c := point_strict x (i := j) (j := i-1) (by omega)
  have d := point_strict x (i := i-1) (j := i) (by omega)
  have eq : i-1+1 = i := by omega
  simp only [leftWins,decide_eq_false_iff_not,eq,gap] at b
  unfold gap
  omega

theorem strict_right {x : Q} {i j : Nat} (h : cell x i = true)
    (hj : i+1 < j) (hb : j ≤ limit) : gap x i < gap x j := by
  have b := ((cell_iff _ _).mp h).2.2.resolve_left (by omega)
  have c := point_strict x (j := i+1) (Nat.lt_succ_self i)
  have d := point_strict x hj
  simp only [leftWins,decide_eq_true_eq] at b
  unfold gap at b
  unfold gap
  omega

theorem local_to_global {x : Q} {i : Nat} (h : cell x i = true) : Nearest x i := by
  obtain ⟨hi,l,r⟩ := (cell_iff _ _).mp h
  refine ⟨hi, fun j hj ne => ?_⟩
  by_cases a : j+1 < i
  · have := strict_left h a
    omega
  by_cases b : i+1 < j
  · have := strict_right h b hj
    omega
  have : j+1 = i ∨ i+1 = j := by omega
  rcases this with e|e
  · have p := l.resolve_left (by omega)
    rw [← e,Nat.add_sub_cancel] at p
    simp only [leftWins,decide_eq_false_iff_not] at p
    subst i
    omega
  · have p := r.resolve_left (by omega)
    simp only [leftWins,decide_eq_true_eq] at p
    subst j
    omega

theorem global_to_local {x : Q} {i : Nat} (h : Nearest x i) : cell x i = true := by
  obtain ⟨hi,k⟩ := h
  apply (cell_iff x i).mpr
  refine ⟨hi,?_,?_⟩
  · by_cases zero : i = 0
    · exact Or.inl zero
    · have a := k (i-1) (by omega) (by omega)
      have eq : i-1+1 = i := by omega
      right
      simp only [leftWins,decide_eq_false_iff_not,eq]
      omega
  · by_cases last : i = limit
    · exact Or.inl last
    · have a := k (i+1) (by omega) (by omega)
      right
      simp only [leftWins,decide_eq_true_eq]
      omega

theorem nearest_iff (x : Q) (i : Nat) : cell x i = true ↔ Nearest x i :=
  ⟨local_to_global,global_to_local⟩

theorem cell_unique {x : Q} {i j : Nat} (h : cell x i = true) (g : cell x j = true) :
    i = j := by
  obtain ⟨hi,p⟩ := local_to_global h
  obtain ⟨hj,q⟩ := local_to_global g
  by_cases ne : i = j
  · exact ne
  have a := p j hj ne
  have b := q i hi (Ne.symm ne)
  have close : ¬ i+1 < j := fun bad => Nat.not_lt_of_le b.1 (strict_right h bad hj)
  have near : ¬ j+1 < i := fun bad => Nat.not_lt_of_le b.1 (strict_left h bad)
  omega

def seek (x : Q) : Nat → Nat → Nat → Nat
  | 0, l, _ => l
  | n+1, l, r =>
    if l = r then l
    else
      let m := (l+r)/2
      if leftWins x m then seek x n l m else seek x n (m+1) r

theorem seek_cell (x : Q) (n l r : Nat) (lr : l ≤ r) (cap : r ≤ limit)
    (size : r+1-l ≤ 2^n)
    (a : l = 0 ∨ leftWins x (l-1) = false)
    (b : r = limit ∨ leftWins x r = true) : cell x (seek x n l r) = true := by
  induction n generalizing l r with
  | zero =>
    have : r = l := by omega
    subst r
    exact (cell_iff _ _).mpr ⟨cap,a,b⟩
  | succ n ih =>
    simp only [seek]
    split
    · rename_i eq
      subst r
      exact (cell_iff _ _).mpr ⟨cap,a,b⟩
    · rw [Nat.pow_succ] at size
      split
      · rename_i h
        exact ih l ((l+r)/2) (by omega) (by omega) (by omega) a (.inr h)
      · rename_i h
        exact ih ((l+r)/2+1) r (by omega) cap (by omega) (.inr (by simpa using h)) b

def rounded (x : Q) : Nat := seek x 63 0 limit

theorem rounded_cell (x : Q) : cell x (rounded x) = true :=
  seek_cell x 63 0 limit (Nat.zero_le _) (Nat.le_refl _) (by decide)
    (.inl rfl) (.inl rfl)

theorem rounded_nearest (x : Q) : Nearest x (rounded x) := local_to_global (rounded_cell x)

theorem certificate_iff (x : Q) (i : Nat) : cell x i = true ↔ rounded x = i :=
  ⟨fun h => cell_unique (rounded_cell x) h, fun h => h ▸ rounded_cell x⟩

theorem overflow_iff (x : Q) : rounded x = limit ↔
    point x (limit-1) + point x limit ≤ 2 * scaled x := by
  have pos : limit ≠ 0 := by decide
  have odd : (limit-1)%2 ≠ 0 := by decide
  have last : limit-1+1 = limit := by decide
  rw [← certificate_iff,cell_iff]
  simp only [Nat.le_refl, true_and, pos, false_or, true_or, and_true]
  rw [← Bool.not_eq_true, midpoint, last]
  omega

def signOK (x : Q) (w : Nat) := decide (x.n = 0) || (sign w == decide (x.n < 0))
def accepts (x : Q) (w : Nat) :=
  decide (w < 18446744073709551616 ∧ exp w < 2047) && signOK x w && cell x (index w)

theorem accepts_iff (x : Q) (w : Nat) : accepts x w = true ↔
    valid w ∧ (x.n = 0 ∨ sign w = decide (x.n < 0)) ∧ Nearest x (index w) := by
  simp [accepts, signOK, valid, nearest_iff,and_assoc]

theorem exact_has_zero_gap {x : Q} {w : Nat} (h : same x (decode w)) :
    gap x (index w) = 0 := by
  rw [gap_zero,point,ticks_index,quantized h]

theorem zero_gap_nearest {x : Q} {i : Nat} (hi : i ≤ limit) (z : gap x i = 0) :
    Nearest x i := by
  refine ⟨hi,fun j _ ne => ⟨by rw [z]; exact Nat.zero_le _,?_⟩⟩
  intro eq
  have a := (gap_zero x i).mp z
  have b := (gap_zero x j).mp (eq.symm.trans z)
  rcases Nat.lt_or_gt_of_ne ne with l|r
  · have := point_strict x l
    omega
  · have := point_strict x r
    omega

theorem zero_gap_exact {x : Q} {w : Nat} (z : gap x (index w) = 0)
    (h : x.n = 0 ∨ sign w = decide (x.n < 0)) : same x (decode w) := by
  have m := (gap_zero _ _).mp z
  rw [point,ticks_index,scaled] at m
  simp only [same, decode]
  rw [← signed_mul, ← m, signed_mul]
  rcases h with hz|hs
  · rw [hz]; cases sign w <;> rfl
  · rw [hs,signed_original]

theorem rounds_exact_iff {x : Q} {w : Nat} (h : accepts x w = true) :
    same x (decode w) ↔ fits x = true := by
  obtain ⟨v,s,n⟩ := (accepts_iff _ _).mp h
  refine ⟨fits_of_word v,fun good => ?_⟩
  obtain ⟨k,kv,eq⟩ := (fits_iff x).mp good
  have z := exact_has_zero_gap eq
  have g := zero_gap_nearest (Nat.le_of_lt (index_lt kv)) z
  have e := cell_unique (global_to_local n) (global_to_local g)
  apply zero_gap_exact _ s
  rw [e,z]

end ExactRound
