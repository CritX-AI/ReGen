import ExactWire
/- Numeric evidence policy for the JSON / TOML receiver panel.
   Use actual readback and a separate decimal comparison. -/
namespace ExactGate
open Exact ExactRound ExactWire

def bitWord (x : Q) : Nat :=
  (if x.n < 0 then 9223372036854775808 else 0) + rounded x

theorem finite_word {x : Q} (h : rounded x < limit) :
    valid (bitWord x) ∧ sign (bitWord x) = decide (x.n < 0) ∧
      index (bitWord x) = rounded x := by
  unfold limit at h
  by_cases hn : x.n < 0 <;>
    simp only [valid,bitWord,exp,sign,index,hn,if_true,if_false,decide_true,decide_false,
      decide_eq_true_eq,decide_eq_false_iff_not] <;> omega

theorem finite_iff (x : Q) : (∃ w, accepts x w = true) ↔ rounded x < limit := by
  constructor
  · rintro ⟨w,h⟩
    obtain ⟨v,_,n⟩ := (accepts_iff _ _).mp h
    rw [(certificate_iff _ _).mp (global_to_local n)]
    exact index_lt v
  · intro h
    obtain ⟨v,s,i⟩ := finite_word h
    exact ⟨bitWord x,(accepts_iff _ _).mpr ⟨v,Or.inr s, i.symm ▸ rounded_nearest x⟩⟩

theorem overflow_no_word (x : Q) :
    cell x limit = true ↔ ¬ ∃ w, accepts x w = true := by
  have := (rounded_nearest x).1
  rw [certificate_iff, finite_iff]
  omega

theorem overflow_inexact {x : Q} (h : cell x limit = true) : fits x = false := by
  apply Bool.eq_false_iff.mpr
  intro good
  obtain ⟨w,v,e⟩ := (fits_iff x).mp good
  have k := index_lt v
  have n := zero_gap_nearest (Nat.le_of_lt k) (exact_has_zero_gap e)
  have := cell_unique (global_to_local n) h
  omega

theorem observed_unique {x : Q} {v w : Nat} (a : accepts x v = true) (b : accepts x w = true)
    (nz : x.n ≠ 0) : v = w := by
  obtain ⟨u,s,r⟩ := (accepts_iff _ _).mp a
  obtain ⟨t,z,q⟩ := (accepts_iff _ _).mp b
  have e := cell_unique (global_to_local r) (global_to_local q)
  have f := (s.resolve_left nz).trans (z.resolve_left nz).symm
  unfold sign at f
  simp only [decide_eq_decide] at f
  unfold index at e
  unfold valid at u t
  omega

inductive Reading where
  | integerValue (z : Int)
  | binaryValue (bits : Nat)
  deriving DecidableEq

def readValue : Reading → Q
  | .integerValue z => integer z
  | .binaryValue w => decode w

def inRange (z : Int) := decide (-9223372036854775808 ≤ z ∧ z ≤ 9223372036854775807)
def agrees (a b : Q) := decide (a.n * (b.d : Int) = b.n * (a.d : Int))
def verifies (t : Token) : Reading → Bool
  | .integerValue z => integral t && inRange z && decide ((value t).n = z)
  | .binaryValue w => !(integral t) && accepts (value t) w

def mustRefuse (t : Token) : Bool :=
  if integral t then !(inRange (value t).n) else cell (value t) limit

theorem agrees_iff (a b : Q) : agrees a b = true ↔ same a b := by
  simp [agrees,same]

theorem integer_iff (t : Token) (z : Int) :
    verifies t (.integerValue z) = true ↔
      integral t = true ∧ (-9223372036854775808 ≤ z ∧ z ≤ 9223372036854775807) ∧
        (value t).n = z := by
  simp [verifies,inRange,and_assoc]

theorem binary_iff (t : Token) (w : Nat) :
    verifies t (.binaryValue w) = true ↔ integral t = false ∧ valid w ∧
      ((value t).n = 0 ∨ sign w = decide ((value t).n < 0)) ∧ Nearest (value t) (index w) := by
  simp [verifies,accepts_iff]

theorem refusal_iff (t : Token) :
    mustRefuse t = true ↔ ¬ ∃ r, verifies t r = true := by
  cases h : integral t with
  | true =>
    simp only [mustRefuse,h,if_true,Bool.not_eq_true']
    constructor
    · rintro g ⟨r,k⟩
      cases r with
      | integerValue z =>
        simp only [verifies,h,Bool.true_and,Bool.and_eq_true,decide_eq_true_eq] at k
        rw [k.2,k.1] at g
        contradiction
      | binaryValue w => simp [verifies,h] at k
    · intro k
      apply Bool.eq_false_iff.mpr
      intro hr
      exact k ⟨.integerValue (value t).n,by simp [verifies,h,hr]⟩
  | false =>
    simp only [mustRefuse,h,if_false,Bool.false_eq_true,overflow_no_word]
    constructor
    · rintro bad ⟨r,g⟩
      cases r with
      | integerValue z => simp [verifies,h] at g
      | binaryValue w => exact bad ⟨w,by simpa [verifies,h] using g⟩
    · rintro bad ⟨w,g⟩
      exact bad ⟨.binaryValue w,by simp [verifies,h,g]⟩

def predicted (t : Token) : Option Reading :=
  if mustRefuse t then none
  else if integral t then some (.integerValue (value t).n)
  else some (.binaryValue (bitWord (value t)))

theorem predicted_none (t : Token) :
    predicted t = none ↔ mustRefuse t = true := by
  unfold predicted
  split <;> simp_all
  split <;> simp

theorem predicted_ok {t : Token} {r : Reading} (h : predicted t = some r) :
    verifies t r = true := by
  unfold predicted at h
  split at h
  · contradiction
  · rename_i ok
    split at h
    · rename_i k
      simp [mustRefuse,k] at ok
      cases Option.some.inj h
      simp [verifies,k,ok]
    · rename_i k
      simp [mustRefuse,k,certificate_iff] at ok
      have l := (rounded_nearest (value t)).1
      have lt : rounded (value t) < limit := by omega
      obtain ⟨v,s,i⟩ := finite_word lt
      cases Option.some.inj h
      simp [verifies,k,accepts_iff,v,s,i,rounded_nearest]

theorem verified_value {t : Token} {r : Reading} (h : verifies t r = true) :
    same (value t) (readValue r) ↔ integral t = true ∨ fits (value t) = true := by
  cases r with
  | integerValue z =>
    obtain ⟨k,_,v⟩ := (integer_iff t z).mp h
    have d := (integer_value k).2
    simp [same,readValue,integer,d,v,k]
  | binaryValue w =>
    simp only [verifies,Bool.and_eq_true,Bool.not_eq_true'] at h
    simp [readValue,h.1,rounds_exact_iff h.2]

theorem inexact_separates {t : Token} {r : Reading} (h : verifies t r = true)
    (ne : ¬ same (value t) (readValue r)) :
    ¬ (∃ w, valid w ∧ same (value t) (decode w)) ∧
      ∃ k, cut (value t) k ≠ cut (readValue r) k := by
  have n := fun hp => ne ((verified_value h).mpr hp)
  have nofit : fits (value t) = false := Bool.eq_false_iff.mpr (fun f => n (Or.inr f))
  refine ⟨fun a => n (Or.inr ((fits_iff _).mpr a)),?_⟩
  cases r with
  | integerValue z => exact False.elim (n (.inl ((integer_iff _ _).mp h).1))
  | binaryValue w => exact some_cut_changes nofit ((binary_iff _ _).mp h).2.1

def json (xs : Bytes) := [123,34,120,34,58] ++ xs ++ [125,10]
def toml (xs : Bytes) := [34,120,34,32,61,32] ++ xs ++ [10]

inductive Observation where
  | withheld
  | installed (product : Bytes) (receiver : Reading) (decimalRead : Q)

inductive Grade where
  | exactValue | inexactValue | refused | invalid
  deriving DecidableEq

def review (token input : Bytes) (exitCode : Nat) (obs : Observation) : Grade :=
  if json token ≠ input then .invalid else
  match readToken token with
  | none => .invalid
  | some t =>
    match obs with
    | .withheld => if exitCode = 3 ∧ mustRefuse t = true then .refused else .invalid
    | .installed product r q =>
        if exitCode = 0 ∧ toml token = product ∧ agrees (value t) q = true ∧ verifies t r = true
        then if agrees (value t) (readValue r) then .exactValue else .inexactValue
        else .invalid

def Evidence (token input : Bytes) (exitCode : Nat) (product : Bytes)
    (r : Reading) (q : Q) (t : Token) : Prop :=
  json token = input ∧ readToken token = some t ∧ exitCode = 0 ∧
    toml token = product ∧ same (value t) q ∧ verifies t r = true

theorem review_exact (xs src : Bytes) (ec : Nat) (dest : Bytes) (r : Reading) (q : Q) :
    review xs src ec (.installed dest r q) = .exactValue ↔
    ∃ t, Evidence xs src ec dest r q t ∧ same (value t) (readValue r) := by
  cases h : readToken xs with
  | none => simp [review,Evidence,h]
  | some t =>
    simp only [review,h,Evidence,← agrees_iff]
    split <;> simp_all <;> grind

theorem review_inexact (xs src : Bytes) (ec : Nat) (dest : Bytes) (r : Reading) (q : Q) :
    review xs src ec (.installed dest r q) = .inexactValue ↔
    ∃ t, Evidence xs src ec dest r q t ∧ ¬ same (value t) (readValue r) := by
  cases h : readToken xs with
  | none => simp [review,Evidence,h]
  | some t =>
    simp only [review,h,Evidence,← agrees_iff]
    split <;> simp_all <;> grind

theorem review_refused (xs src : Bytes) (ec : Nat) :
    review xs src ec .withheld = .refused ↔
    json xs = src ∧ ec = 3 ∧
    ∃ t, readToken xs = some t ∧ ¬ ∃ r, verifies t r = true := by
  cases h : readToken xs with
  | none => simp [review,h]
  | some t =>
    simp only [review,h,← refusal_iff]
    split <;> simp_all <;> grind

theorem two_reader_decision {xs src dest : Bytes} {ec : Nat} {r : Reading} {q : Q}
    (h : review xs src ec (.installed dest r q) = .exactValue) :
    ∀ threshold, cut q threshold = cut (readValue r) threshold := by
  obtain ⟨_,e,qv⟩ := (review_exact _ _ _ _ _ _).mp h
  exact (all_cuts_iff _ _).mpr (same_trans (same_symm e.2.2.2.2.1) qv)

theorem discrepancy_witness {xs src dest : Bytes} {ec : Nat} {r : Reading} {q : Q}
    (h : review xs src ec (.installed dest r q) = .inexactValue) :
    ∃ threshold, cut q threshold ≠ cut (readValue r) threshold := by
  obtain ⟨_,e,qv⟩ := (review_inexact _ _ _ _ _ _).mp h
  obtain ⟨_,k,hk⟩ := inexact_separates e.2.2.2.2.2 qv
  exact ⟨k,fun g => hk (((all_cuts_iff _ _).mpr e.2.2.2.2.1 k).trans g)⟩

end ExactGate
