import Std
/- Positive source accounting with a separate column for permitted omissions.
   The source and grants must be fixed by an independent owner. -/
namespace Ledger
abbrev Bytes := List Nat
structure Piece where
  id : Nat
  data : Bytes
  deriving DecidableEq, Repr
structure Permit where
  run : Nat
  owner : Nat
  item : Piece
  deriving DecidableEq, Repr
structure Plan where
  run : Nat
  owner : Nat
  bytes : Bytes
  parts : List Piece
  grants : List Permit
  deriving DecidableEq
structure Entry where
  item : Piece
  emitted : Option Bytes
  deriving DecidableEq

def mass (p : Piece) := p.data.length + 1
def total (ps : List Piece) := (ps.map mass).sum
def grant (p : Plan) (i : Piece) : Permit := ⟨p.run,p.owner,i⟩
def emitted (e : Entry) := e.emitted.getD []
def actual (xs : List Entry) := xs.flatMap emitted
def faithful (e : Entry) := decide (e.emitted = some e.item.data)
def licensed (p : Plan) (e : Entry) :=
  faithful e || (e.emitted.isNone && p.grants.contains (grant p e.item))
def score (f : Entry → Bool) (xs : List Entry) :=
  ((xs.filter f).map (fun r => mass r.item)).sum

def admitted (p : Plan) :=
  decide (p.parts ≠ [] ∧ (p.parts.map Piece.id).Nodup ∧ p.parts.flatMap Piece.data = p.bytes)
def grade (p : Plan) (xs : List Entry) (disk : Bytes) (f : Entry → Bool) :=
  admitted p && decide (xs.map Entry.item = p.parts ∧ actual xs = disk ∧
    score f xs = total p.parts)

theorem score_cons (f : Entry → Bool) (e : Entry) (xs : List Entry) :
    score f (e::xs) = (if f e then mass e.item else 0) + score f xs := by
  cases h : f e <;> simp [score,h]

theorem balance (f : Entry → Bool) (xs : List Entry) :
    score f xs + score (fun x => !f x) xs = total (xs.map Entry.item) := by
  induction xs with
  | nil => rfl
  | cons e xs ih =>
    rw [score_cons,score_cons]
    change _ = mass e.item + total (xs.map Entry.item)
    cases h : f e <;> simp <;> omega

theorem bounded (f : Entry → Bool) (xs : List Entry) :
    score f xs ≤ total (xs.map Entry.item) :=
  Nat.le.intro (balance f xs)

theorem full_iff (f : Entry → Bool) (xs : List Entry) :
    score f xs = total (xs.map Entry.item) ↔ ∀ r ∈ xs, f r = true := by
  induction xs with
  | nil => simp [total,score]
  | cons e xs ih =>
    rw [score_cons]
    change (_ = mass e.item + total (xs.map Entry.item)) ↔ _
    cases h : f e with
    | true => simp [h,ih]
    | false =>
      have le := bounded f xs
      have pos : 0 < mass e.item := Nat.zero_lt_succ _
      simp [h]
      omega

theorem total_length (parts : List Piece) :
    total parts = (parts.flatMap Piece.data).length + parts.length := by
  induction parts with
  | nil => rfl
  | cons a xs ih =>
    change mass a + total xs = _
    rw [ih]
    simp only [mass,List.flatMap_cons,List.length_append,List.length_cons]
    omega

theorem positive {p : Plan} (hp : admitted p = true) : 0 < total p.parts := by
  rw [total_length]
  have h := List.length_pos_iff.mpr (of_decide_eq_true hp).1
  omega

variable {p : Plan} {xs : List Entry} {b : Bytes} {f : Entry → Bool}
theorem grade_iff :
    grade p xs b f = true ↔ admitted p = true ∧ xs.map Entry.item = p.parts ∧
      actual xs = b ∧ ∀ r ∈ xs, f r = true := by
  simp only [grade,Bool.and_eq_true_iff,decide_eq_true_eq]
  constructor
  · rintro ⟨a,hs,hb,sc⟩
    exact ⟨a,hs,hb,(full_iff ..).mp (sc.trans (congrArg total hs.symm))⟩
  · rintro ⟨a,hs,hb,all⟩
    exact ⟨a,hs,hb,((full_iff ..).mpr all).trans (congrArg total hs)⟩

theorem distinct (h : grade p xs b f = true) :
    (xs.map (fun x => x.item.id)).Nodup := by
  obtain ⟨a,hx,_⟩ := grade_iff.mp h
  have hn := (of_decide_eq_true a).2.1
  rw [← hx,List.map_map] at hn
  exact hn

theorem occurrence (h : grade p xs b f = true) {i : Piece} (hi : i ∈ p.parts) :
    ∃ r ∈ xs, r.item = i ∧ f r = true := by
  obtain ⟨_,hx,_,hall⟩ := grade_iff.mp h
  rw [← hx] at hi
  obtain ⟨r,hr,eq⟩ := List.mem_map.mp hi
  exact ⟨r,hr,eq,hall r hr⟩

theorem exact_pieces (h : ∀ r ∈ xs, faithful r = true) :
    actual xs = (xs.map Entry.item).flatMap Piece.data := by
  induction xs with
  | nil => rfl
  | cons r rs ih =>
    have e : r.emitted = some r.item.data := of_decide_eq_true (h r (by simp))
    have q := ih (fun a ha => h a (by simp [ha]))
    change emitted r ++ actual rs = r.item.data ++ (rs.map Entry.item).flatMap Piece.data
    simp [q,emitted,e]

theorem conservation (h : grade p xs b faithful = true) : b = p.bytes := by
  obtain ⟨a,hx,rfl,hall⟩ := grade_iff.mp h
  rw [exact_pieces hall,hx]
  exact (of_decide_eq_true a).2.2

theorem omission {r : Entry} (h : grade p xs b (licensed p) = true)
    (hr : r ∈ xs) (loss : r.emitted ≠ some r.item.data) :
    r.emitted = none ∧ ⟨p.run,p.owner,r.item⟩ ∈ p.grants := by
  have q := (grade_iff.mp h).2.2.2 r hr
  simpa [licensed,faithful,loss,grant] using q

theorem no_substitution {r : Entry} {x : Bytes} (h : grade p xs b (licensed p) = true)
    (hr : r ∈ xs) (seen : r.emitted = some x) : x = r.item.data := by
  by_cases k : r.emitted = some r.item.data
  · exact Option.some.inj (seen.symm.trans k)
  · have eq := (omission h hr k).1
    rw [seen] at eq
    contradiction

theorem no_permits (h : grade p xs b (licensed p) = true) (empty : p.grants = []) :
    grade p xs b faithful = true := by
  obtain ⟨a,hx,hb,_⟩ := grade_iff.mp h
  refine grade_iff.mpr ⟨a,hx,hb,fun r hr => decide_eq_true ?_⟩
  by_cases e : r.emitted = some r.item.data
  · exact e
  · have q := (omission h hr e).2
    simp [empty] at q

def copy (ps : List Piece) := ps.map (fun i => Entry.mk i (some i.data))

theorem copy_works (a : admitted p = true) : grade p (copy p.parts) p.bytes faithful = true := by
  have e : (copy p.parts).map Entry.item = p.parts := by simp [copy,Function.comp_def]
  have v : ∀ r ∈ copy p.parts, faithful r = true := by simp [copy,faithful]
  exact grade_iff.mpr ⟨a,e,by rw [exact_pieces v,e]; exact (of_decide_eq_true a).2.2,v⟩

theorem perfect_iff :
    grade p xs b faithful = true ↔ admitted p = true ∧ xs = copy p.parts ∧ b = p.bytes := by
  constructor
  · intro h
    obtain ⟨a,ids,_,all⟩ := grade_iff.mp h
    refine ⟨a,?_,conservation h⟩
    rw [← ids,copy,List.map_map]
    conv => lhs; rw [← List.map_id xs]
    apply List.map_congr_left
    intro x hx
    have e : x.emitted = some x.item.data := of_decide_eq_true (all x hx)
    cases x with
    | mk i v => change v = some i.data at e; subst v; rfl
  · rintro ⟨a,rfl,rfl⟩
    exact copy_works a

def sample : Plan := ⟨8,6,[42,42],[⟨1,[42]⟩,⟨2,[42]⟩],[]⟩
theorem exchange_invisible :
    let rs := (copy sample.parts).reverse
    actual rs = sample.bytes ∧ score faithful rs = total sample.parts ∧
    grade sample rs sample.bytes faithful = false := by decide +kernel
theorem allowance_distinct :
    ∃ q ys bytes, grade q ys bytes (licensed q) = true ∧
      grade q ys bytes faithful = false ∧ bytes ≠ q.bytes := by
  refine ⟨{sample with grants := [⟨8,6,⟨1,[42]⟩⟩]},
    [⟨⟨1,[42]⟩,none⟩,⟨⟨2,[42]⟩,some [42]⟩],[42],?_⟩
  decide +kernel
end Ledger
