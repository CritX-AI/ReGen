import Std
/- Mathematical comparison at the receiving boundary. The formal bit
   semantics uses integer multiples of the least positive subnormal.
   Signed zero is explicitly identified by value. -/
namespace Exact

structure Q where
  n : Int
  d : Nat
  pos : 0 < d

def integer (z : Int) : Q := ⟨z, 1, by decide⟩
def decimal (z : Int) (places : Nat) : Q := ⟨z,10^places,Nat.pow_pos (by decide)⟩

def same (x y : Q) : Prop := x.n * (y.d : Int) = y.n * (x.d : Int)
def below (x y : Q) : Prop := x.n * (y.d : Int) ≤ y.n * (x.d : Int)
def cut (x threshold : Q) : Bool := decide (x.n * (threshold.d : Int) ≤ threshold.n * (x.d : Int))

theorem same_refl (x : Q) : same x x := rfl
theorem same_symm {x y : Q} (h : same x y) : same y x := Eq.symm h
theorem below_refl (x : Q) : below x x := Int.le_refl _
theorem below_both (x y : Q) : same x y ↔ below x y ∧ below y x := by
  unfold same below
  omega

theorem below_trans {x y z : Q} (h : below x y) (k : below y z) : below x z := by
  apply Int.le_of_mul_le_mul_right (a := (y.d : Int)) _ (Int.ofNat_lt.mpr y.pos)
  calc
    x.n * (z.d : Int) * (y.d : Int) = x.n * (y.d : Int) * (z.d : Int) := by ac_rfl
    _ ≤ y.n * (x.d : Int) * (z.d : Int) := Int.mul_le_mul_of_nonneg_right h (by omega)
    _ = y.n * (z.d : Int) * (x.d : Int) := by ac_rfl
    _ ≤ z.n * (y.d : Int) * (x.d : Int) := Int.mul_le_mul_of_nonneg_right k (by omega)
    _ = z.n * (x.d : Int) * (y.d : Int) := by ac_rfl

theorem same_trans {x y z : Q} (h : same x y) (k : same y z) : same x z := by
  obtain ⟨a,b⟩ := (below_both _ _).mp h
  obtain ⟨c,d⟩ := (below_both _ _).mp k
  exact (below_both _ _).mpr ⟨below_trans a c, below_trans d b⟩

theorem cut_iff (x y : Q) : cut x y = true ↔ below x y := by
  simp [cut, below]

theorem cut_monotone {x y t : Q} (h : below x y) (g : cut y t = true) : cut x t = true :=
  (cut_iff _ _).mpr (below_trans h ((cut_iff _ _).mp g))

theorem cut_self (x : Q) : cut x x = true := (cut_iff _ _).mpr (below_refl x)

theorem all_cuts_iff (x y : Q) : (∀ t, cut x t = cut y t) ↔ same x y := by
  constructor
  · intro h
    exact (below_both _ _).mpr ⟨(cut_iff _ _).mp ((h y).trans (cut_self y)),
      (cut_iff _ _).mp ((h x).symm.trans (cut_self x))⟩
  · intro h t
    obtain ⟨a,b⟩ := (below_both _ _).mp h
    exact Bool.eq_iff_iff.mpr ⟨cut_monotone b,cut_monotone a⟩

def Stable (lo hi t : Q) : Prop :=
  ∀ x, below lo x → below x hi → cut x t = cut lo t

theorem stable_iff {lo hi : Q} (h : below lo hi) (t : Q) :
    Stable lo hi t ↔ cut lo t = cut hi t := by
  constructor
  · intro k
    exact (k hi h (below_refl hi)).symm
  · intro k x l r
    exact Bool.eq_iff_iff.mpr ⟨cut_monotone l, fun e => cut_monotone r (k.symm.trans e)⟩

theorem destabilizing_pair {lo hi : Q} (h : below lo hi) (t : Q) :
    ¬ Stable lo hi t ↔ below lo t ∧ ¬ below hi t := by
  rw [stable_iff h, ← cut_iff, ← cut_iff]
  have m := cut_monotone (t := t) h
  cases a : cut lo t <;> cases b : cut hi t <;> simp_all

theorem narrow_stable {a b x y t : Q} (h : Stable a b t)
    (u : below a x) (v : below x y) (w : below y b) : Stable x y t := by
  exact (stable_iff v t).mpr ((h x u (below_trans v w)).trans
    (h y (below_trans u v) w).symm)

theorem decimal_scale (z : Int) (q k : Nat) :
    same (decimal z q) (decimal (z * (10^k : Nat)) (q+k)) := by
  simp only [same, decimal, Nat.pow_add, Int.natCast_mul]
  ac_rfl

/- Raw unsigned word with the sign in bit 63, biased exponent in bits
   52 to 62 and fraction in bits 0 to 51. Values of invalid words are
   deliberately ignored by the public gate. -/
def frac (w : Nat) := w % 4503599627370496
def exp (w : Nat) := (w / 4503599627370496) % 2048
def sign (w : Nat) := decide (9223372036854775808 ≤ w)
def valid (w : Nat) : Prop := w < 18446744073709551616 ∧ exp w < 2047
def pack (neg : Bool) (e f : Nat) :=
  (if neg then 9223372036854775808 else 0) + e * 4503599627370496 + f

def units (e f : Nat) : Nat := if e = 0 then f else (2^52+f) * 2^(e-1)
def signed (neg : Bool) (n : Nat) : Int := if neg then -(n : Int) else n
def decode (w : Nat) : Q :=
  ⟨signed (sign w) (units (exp w) (frac w)), 2^1074, Nat.two_pow_pos _⟩
def scaled (x : Q) := x.n.natAbs * 2^1074
def magnitude (x : Q) := scaled x / x.d
def shift (n : Nat) := n.log2 - 52
def mant (n : Nat) := n / 2^(shift n)
def fits (x : Q) : Bool :=
  let n := magnitude x
  decide (scaled x % x.d = 0 ∧ shift n ≤ 2045 ∧ n % 2^(shift n) = 0)

def code (n : Nat) : Nat × Nat :=
  if n < 2^52 then (0,n) else (shift n + 1, mant n - 2^52)
def encode (x : Q) : Nat :=
  let c := code (magnitude x)
  pack (decide (x.n < 0)) c.1 c.2

theorem frac_bound (w : Nat) : frac w < 2^52 := Nat.mod_lt _ (by decide)

theorem pack_fields (neg : Bool) (e f : Nat) (he : e < 2047) (hf : f < 2^52) :
    valid (pack neg e f) ∧ sign (pack neg e f) = neg ∧
    exp (pack neg e f) = e ∧ frac (pack neg e f) = f := by
  change f < 4503599627370496 at hf
  unfold valid sign exp frac pack
  cases neg <;> simp only [Bool.false_eq_true, if_false, if_true, decide_eq_true_eq,
    decide_eq_false_iff_not] <;> omega

theorem unpack (w : Nat) (h : valid w) : pack (sign w) (exp w) (frac w) = w := by
  unfold valid at h
  unfold pack sign exp frac
  split <;> simp_all only [decide_eq_true_eq] <;> omega

theorem signed_abs (neg : Bool) (n : Nat) : (signed neg n).natAbs = n := by
  cases neg <;> simp [signed]

theorem signed_original (z : Int) : signed (decide (z < 0)) z.natAbs = z := by
  simp only [signed, decide_eq_true_eq]
  split <;> omega

theorem signed_mul (neg : Bool) (a b : Nat) :
    signed neg (a*b) = signed neg a * (b : Int) := by
  cases neg <;> simp [signed,Int.neg_mul]

theorem mant_upper (n : Nat) : mant n < 2^53 := by
  apply (Nat.div_lt_iff_lt_mul (Nat.two_pow_pos (shift n))).mpr
  rw [← Nat.pow_add]
  exact Nat.lt_of_lt_of_le Nat.lt_log2_self
    (Nat.pow_le_pow_right (by decide) (by unfold shift; omega))

theorem mant_lower {n : Nat} (h : 2^52 ≤ n) : 2^52 ≤ mant n := by
  have hn : n ≠ 0 := by omega
  have hb := (Nat.le_log2 hn).mpr h
  apply (Nat.le_div_iff_mul_le (Nat.two_pow_pos (shift n))).mpr
  rw [← Nat.pow_add]
  exact (Nat.le_log2 hn).mp (by unfold shift; omega)

theorem normal_shift {f e : Nat} (hf : f < 2^52) :
    shift ((2^52+f)*2^e) = e := by
  let n := (2^52+f)*2^e
  have lo : 2^(52+e) ≤ n := by
    rw [Nat.pow_add]
    exact Nat.mul_le_mul_right _ (Nat.le_add_right _ _)
  have hi : n < 2^(53+e) := by
    rw [Nat.pow_add]
    exact Nat.mul_lt_mul_of_pos_right (by omega) (Nat.two_pow_pos _)
  have hn : n ≠ 0 := Nat.ne_of_gt (Nat.lt_of_lt_of_le (Nat.two_pow_pos _) lo)
  have := (Nat.le_log2 hn).mpr lo
  have := (Nat.log2_lt hn).mpr hi
  change n.log2 - 52 = e
  omega

theorem small_shift {n : Nat} (h : n < 2^52) : shift n = 0 := by
  by_cases hn : n = 0
  · subst n; rfl
  · have := (Nat.log2_lt hn).mpr h
    unfold shift
    omega

theorem shift_units {e f : Nat} (hf : f < 2^52) :
    shift (units e f) = e - 1 := by
  cases e with
  | zero => exact small_shift hf
  | succ e => exact normal_shift hf

theorem roundtrip_fields {e f : Nat} (hf : f < 2^52) :
    code (units e f) = (e,f) := by
  cases e with
  | zero => simp [code,units,hf]
  | succ e =>
    have lo : 2^52 ≤ (2^52+f) * 2^e :=
      Nat.le_trans (Nat.le_add_right _ _)
        (Nat.le_mul_of_pos_right _ (Nat.two_pow_pos _))
    simp [code,units,mant,Nat.not_lt.mpr lo, normal_shift hf,Nat.mul_div_cancel _ (Nat.two_pow_pos _)]

theorem code_correct {n : Nat} (he : shift n ≤ 2045) (hf : n % 2^(shift n) = 0) :
    (code n).1 < 2047 ∧ (code n).2 < 2^52 ∧ units (code n).1 (code n).2 = n := by
  by_cases small : n < 2^52
  · simp [code,small,units]
  · have hi := mant_upper n
    have low := mant_lower (Nat.le_of_not_lt small)
    have h : 2^52 + (mant n - 2^52) = mant n := by omega
    simp only [code,if_neg small, units, Nat.succ_ne_zero, if_false,
      Nat.add_one_sub_one, h]
    exact ⟨by omega,by omega,Nat.div_mul_cancel (Nat.dvd_of_mod_eq_zero hf)⟩

theorem quantized {x : Q} {w : Nat} (h : same x (decode w)) :
    scaled x = units (exp w) (frac w) * x.d := by
  have eq := congrArg Int.natAbs h
  simpa only [decode,Int.natAbs_mul,Int.natAbs_natCast,signed_abs,scaled] using eq

theorem exact_magnitude {x : Q} {w : Nat} (h : same x (decode w)) :
    magnitude x = units (exp w) (frac w) := by
  rw [magnitude,quantized h,Nat.mul_div_cancel _ x.pos]

theorem fits_of_word {x : Q} {w : Nat} (hw : valid w) (h : same x (decode w)) :
    fits x = true := by
  simp only [fits,decide_eq_true_eq,exact_magnitude h,shift_units (frac_bound w)]
  have he := hw.2
  refine ⟨Nat.mod_eq_zero_of_dvd ⟨_,(quantized h).trans (Nat.mul_comm _ _)⟩,by omega,?_⟩
  unfold units
  split
  · rename_i h0
    simp [h0,Nat.mod_one]
  · exact Nat.mod_eq_zero_of_dvd (Nat.dvd_mul_left _ _)

theorem fits_encode {x : Q} (h : fits x = true) :
    valid (encode x) ∧ same x (decode (encode x)) := by
  simp only [fits,decide_eq_true_eq] at h
  obtain ⟨e,f,c⟩ := code_correct h.2.1 h.2.2
  obtain ⟨hw,sg,ex,fr⟩ := pack_fields (decide (x.n < 0)) _ _ e f
  refine ⟨hw,?_⟩
  simp only [same,decode,encode,sg,ex,fr,c]
  have mul : magnitude x * x.d = x.n.natAbs * 2^1074 :=
    Nat.div_mul_cancel (Nat.dvd_of_mod_eq_zero h.left)
  rw [← signed_mul,mul,signed_mul,signed_original]

theorem fits_iff (x : Q) :
    fits x = true ↔ ∃ w, valid w ∧ same x (decode w) :=
  ⟨fun h => ⟨encode x, fits_encode h⟩, fun ⟨_,v,h⟩ => fits_of_word v h⟩

theorem no_reader {x : Q} (h : fits x = false) (w : Nat) (hw : valid w) :
    ¬ same x (decode w) := fun he => Bool.false_ne_true (h.symm.trans (fits_of_word hw he))

theorem fields_unique {x : Q} {v w : Nat} (a : same x (decode v)) (b : same x (decode w)) :
    exp v = exp w ∧ frac v = frac w := by
  have step := congrArg code ((exact_magnitude a).symm.trans (exact_magnitude b))
  rw [roundtrip_fields (frac_bound v),roundtrip_fields (frac_bound w)] at step
  exact Prod.mk.inj step

theorem same_decisions {x : Q} {w : Nat} (hw : valid w) :
    (∀ t, cut x t = cut (decode w) t) → fits x = true :=
  fun h => fits_of_word hw ((all_cuts_iff _ _).mp h)

theorem some_cut_changes {x : Q} (h : fits x = false) {w : Nat} (hw : valid w) :
    ∃ t, cut x t ≠ cut (decode w) t := by
  by_cases hh : cut x x = cut (decode w) x
  · refine ⟨decode w,fun he => no_reader h w hw ?_⟩
    exact (below_both _ _).mpr ⟨(cut_iff _ _).mp (he.trans (cut_self _)),
      (cut_iff _ _).mp (hh.symm.trans (cut_self _))⟩
  · exact ⟨x,hh⟩

theorem tenths_obstruction : ∀ w, valid w → ¬ same (decimal 1 1) (decode w) :=
  no_reader (by decide +kernel)

theorem underflow_obstruction : ∀ w, valid w → ¬ same (decimal 1 400) (decode w) :=
  no_reader (by decide +kernel)

theorem spacing_obstruction : ∀ w, valid w → ¬ same (integer 9007199254740993) (decode w) :=
  no_reader (by decide +kernel)

end Exact
