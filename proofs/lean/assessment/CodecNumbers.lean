import CodecDepth
/- Integer spelling, the admitted byte alphabet, and provenance of a
   threshold value. These claims are properties of the restricted grammar. -/
namespace CodecNumbers
open Codec CodecDepth

def normal : Bytes → Prop
 | [] => True
 | a::xs => 49 ≤ a ∧ a ≤ 57 ∧ xs.all digit = true

theorem digits_append (x : Bytes) (a : Nat) :
    digits (x ++ [a]) = digits x * 10 + (a-48) := by
  simp [digits,List.foldl_append]

theorem accumulator (xs : Bytes) (n : Nat) :
    n ≤ xs.foldl (fun p b => p * 10 + (b-48)) n := by
  induction xs generalizing n with
  | nil => exact Nat.le_refl _
  | cons a xs ih =>
    rw [List.foldl_cons]
    exact Nat.le_trans (by omega) (ih _)

theorem normal_zero {x : Bytes} (h : normal x) (z : digits x = 0) : x = [] := by
  cases x with
  | nil => rfl
  | cons a xs =>
    simp only [normal] at h
    have d := accumulator xs (a-48)
    simp [digits] at z
    omega

theorem normal_snoc {x : Bytes} {a : Nat} (h : normal (x ++ [a])) :
    normal x ∧ 48 ≤ a ∧ a ≤ 57 := by
  cases x with
  | nil => simp [normal] at *; omega
  | cons b ys =>
    simp only [List.cons_append,normal,List.all_append,Bool.and_eq_true] at h
    have g : 48 ≤ a ∧ a ≤ 57 := by simpa [digit] using h.2.2.2
    exact ⟨⟨h.1,h.2.1,h.2.2.1⟩,g⟩

theorem normal_unique_rev (x y : Bytes) (hx : normal x.reverse) (hy : normal y.reverse)
    (e : digits x.reverse = digits y.reverse) : x.reverse = y.reverse := by
  induction x generalizing y with
  | nil => exact (normal_zero hy e.symm).symm
  | cons a x ih =>
    cases y with
    | nil => exact normal_zero hx e
    | cons b y =>
      rw [List.reverse_cons] at hx hy
      obtain ⟨px,da⟩ := normal_snoc hx
      obtain ⟨py,db⟩ := normal_snoc hy
      simp only [List.reverse_cons,digits_append] at e
      have ab : a = b := by omega
      have same := ih y px py (by omega)
      simp [same,ab]

theorem normal_unique {x y : Bytes} (hx : normal x) (hy : normal y)
    (e : digits x = digits y) : x = y := by
  simpa using normal_unique_rev x.reverse y.reverse (by simpa) (by simpa) (by simpa)

theorem unsigned_shape {x : Bytes} (h : unsigned x = true) : x = [48] ∨ normal x := by
  cases x with
  | nil => contradiction
  | cons a xs =>
    simp [unsigned,digit] at h
    by_cases c : a = 48
    · simp [c] at h; simp [c,h.1]
    · right; exact ⟨by omega,h.1.1.2,by simpa [digit] using h.2⟩

theorem unsigned_zero {x : Bytes} (h : unsigned x = true) (z : digits x = 0) :
    x = [48] := by
  rcases unsigned_shape h with e|g
  · exact e
  · cases normal_zero g z; contradiction

theorem unsigned_unique {x y : Bytes} (hx : unsigned x = true) (hy : unsigned y = true)
    (e : digits x = digits y) : x = y := by
  rcases unsigned_shape hx with rfl|u
  · exact (unsigned_zero hy e.symm).symm
  rcases unsigned_shape hy with rfl|v
  · exact unsigned_zero hx e
  exact normal_unique u v e

inductive Decimal : Bytes → Int → Prop where
 | pos {x} : unsigned x = true → digits x ≤ 9223372036854775807 → Decimal x (digits x)
 | neg {x} : unsigned x = true → 0 < digits x → digits x ≤ 9223372036854775808 →
      Decimal (45::x) (-(digits x : Int))

theorem decimal_of_read {x : Bytes} {z : Int} (h : numeral x = some z) : Decimal x z := by
  unfold numeral at h
  split at h
  · contradiction
  · split at h
    · rename_i ok
      simp only [Bool.and_eq_true,decide_eq_true_eq] at ok
      cases h
      exact .neg ok.1.1 ok.1.2 ok.2
    · contradiction
  · split at h
    · rename_i ok
      simp only [Bool.and_eq_true,decide_eq_true_eq] at ok
      cases h
      exact .pos ok.1 ok.2
    · contradiction

theorem read_of_decimal {x : Bytes} {z : Int} (h : Decimal x z) : numeral x = some z := by
  cases h with
  | @pos x u b =>
    cases x with
    | nil => contradiction
    | cons a xs =>
      have d := u
      simp [unsigned,digit] at d
      have g : a ≠ 45 := by omega
      unfold numeral
      split
      · contradiction
      · rename_i e; cases e; contradiction
      · rename_i e; cases e; simp [u,b]
  | neg u g b => simp [numeral,u,g,b]

theorem numeral_iff (x : Bytes) (z : Int) : numeral x = some z ↔ Decimal x z :=
  ⟨decimal_of_read,read_of_decimal⟩

theorem decimal_inj {x y : Bytes} {m n : Int} (hx : Decimal x m) (hy : Decimal y n)
    (eq : m = n) : x = y := by
  cases hx with
  | pos ux _ =>
    cases hy with
    | pos uy _ => exact unsigned_unique ux uy (by omega)
    | neg _ _ _ => omega
  | neg ux _ _ =>
    cases hy with
    | pos _ _ => omega
    | neg uy _ _ => exact congrArg (List.cons 45) (unsigned_unique ux uy (by omega))

theorem numeral_inj {x y : Bytes} {z : Int} (hx : numeral x = some z) (hy : numeral y = some z) :
    x = y := decimal_inj (decimal_of_read hx) (decimal_of_read hy) rfl

theorem numeral_zero (x : Bytes) : numeral x = some 0 ↔ x = [48] := by
  exact ⟨fun h => numeral_inj h (by decide +kernel),fun h => h ▸ (by decide +kernel)⟩


/- An integer returned by root lookup has an actual occurrence at nesting zero.
   Equal numerals in two documents must occupy the same numeral bytes, even
   when a full equality test for the documents would fail. -/
def located (k : Bytes) (i : Nat) (d : Doc) (word : Bytes) : Prop :=
  ∃ pre post a s, d = pre ++ .text k :: .assign :: .atom a s :: post ∧
    lastDepth i pre = 0 ∧ word = a::s

theorem located_extend {k word : Bytes} {i : Nat} {t : Tok} {d : Doc}
    (h : located k (change i t) d word) : located k i (t::d) word := by
  obtain ⟨p,q,a,s,rfl,g,w⟩ := h
  exact ⟨t::p,q,a,s,rfl,g,w⟩

theorem lookup_source {k : Bytes} {i : Nat} {d : Doc} {n : Int} (h : lookup k i d = some n) :
    ∃ word, located k i d word ∧ Decimal word n := by
  induction d generalizing i with
  | nil => contradiction
  | cons t ts ih =>
    have onward : lookup k (change i t) ts = some n →
        ∃ word, located k i (t::ts) word ∧ Decimal word n := by
      intro g
      obtain ⟨word,a,b⟩ := ih g
      exact ⟨word,located_extend a,b⟩
    cases t <;> simp only [lookup] at h
    case text x =>
      split at h
      · rename_i e
        obtain ⟨rfl,rfl⟩ := e
        split at h
        · exact ⟨_,⟨[],_,_,_,rfl,rfl,rfl⟩,decimal_of_read h⟩
        · exact onward h
      · exact onward h
    all_goals exact onward h

theorem threshold_source {d : Doc} {n : Int} (h : threshold d = some n) :
    ∃ word, located name 0 d word ∧ Decimal word n ∧
      ∀ alt, numeral alt = some n → alt = word := by
  obtain ⟨w,g,e⟩ := lookup_source h
  exact ⟨w,g,e, fun _ q => numeral_inj q (read_of_decimal e)⟩

theorem common_number {a b : Doc} {n : Int}
    (ha : threshold a = some n) (hb : threshold b = some n) :
    ∃ w, located name 0 a w ∧ located name 0 b w ∧ Decimal w n := by
  obtain ⟨w,l,z,u⟩ := threshold_source ha
  obtain ⟨v,r,y,_⟩ := threshold_source hb
  cases u v (read_of_decimal y)
  exact ⟨_,l,r,z⟩

/- Although the carrier is List Nat, the image of every accepted input
   consists of printable ASCII plus the line feeds of TOML. -/
def allowed (f : Format) (b : Nat) : Prop :=
  (32 ≤ b ∧ b ≤ 126) ∨ (f = .toml ∧ b = 10)

theorem bare_range (a : Nat) (h : bare a = true) : 32 ≤ a ∧ a ≤ 126 := by
  simp [bare,digit] at h
  omega

theorem emit_range (f : Format) (i : Nat) (t : Tok) (h : clean t = true)
    (b : Nat) (m : b ∈ emit f i t) : allowed f b := by
  cases t with
  | text s =>
    simp [emit] at m
    rcases m with rfl|inS|rfl
    · exact .inl (by decide)
    · have a := List.all_eq_true.mp (show s.all simple = true from h) b inS
      simp [simple] at a
      exact .inl (by omega)
    · exact .inl (by decide)
  | atom a s =>
    simp [emit] at m
    simp [clean] at h
    exact .inl (bare_range b (m.elim (fun e => e.symm ▸ h.1) (fun u => h.2 b u)))
  | sep =>
    simp only [emit] at m
    split at m
    · rename_i eq; exact .inr ⟨eq.1,by simpa using m⟩
    · left; simp at m; omega
  | assign => left; simp only [emit] at m; split at m <;> simp at m <;> omega
  | arr | obj | endA | endO => left; simp [emit] at m; omega

theorem wire_range (f : Format) (i : Nat) (d : Doc) (h : lexical d = true)
    (b : Nat) (m : b ∈ wire f i d) : allowed f b := by
  induction d generalizing i with
  | nil => contradiction
  | cons a xs ih =>
    simp only [lexical,Bool.and_eq_true] at h
    rw [wire,List.mem_append] at m
    exact m.elim (emit_range f i a h.1.1 b) (ih _ h.2)

theorem frame_range (f : Format) (d : Doc) (h : valid d = true) (b : Nat)
    (m : b ∈ frame f d) : allowed f b := by
  have lex := ((Bool.and_eq_true _ _).mp h).1
  cases f with
  | json =>
    simp [frame,json] at m
    rcases m with rfl | inB | rfl
    · exact .inl (by decide)
    · exact wire_range .json 0 d lex b inB
    · exact .inl (by decide)
  | toml =>
    simp [frame,toml] at m
    exact m.elim (wire_range .toml 0 d lex b) (fun j => .inr ⟨rfl,j⟩)

theorem outside_refused {f : Format} {w : Bytes} {b : Nat} (m : b ∈ w)
    (bad : ¬ allowed f b) : Codec.read f w = none := by
  rw [refused_iff]
  rintro ⟨d,h,rfl⟩
  exact bad (frame_range f d h b m)

theorem nul_refused (f : Format) (pre post : Bytes) :
    Codec.read f (pre ++ 0 :: post) = none :=
  outside_refused (b:=0) (by simp) (by simp [allowed])

end CodecNumbers
