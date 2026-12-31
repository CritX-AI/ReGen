import Std
/- Abstract interface protocol. None in an admitted request is a measured gap.
   An absent named file requested from a host can stop admission altogether. -/
namespace Measurement
abbrev Member := Option (List Nat)
structure Stats where
  rows : Nat
  missing : Nat
  first : Option Nat
  deriving DecidableEq, Repr

def empty : Stats := ⟨0,0,none⟩
def single : Member → Stats
  | none => ⟨1,1,some 0⟩
  | some _ => ⟨1,0,none⟩

def join (x y : Stats) : Stats :=
  ⟨x.rows+y.rows,x.missing+y.missing,
   match x.first with
   | some i => some i
   | none => y.first.map (x.rows + ·)⟩

def summarize (xs : List Member) := xs.foldr (fun r s => join (single r) s) empty
def merge (chunks : List Stats) := chunks.foldr join empty

theorem left_id (x : Stats) : join empty x = x := by
  cases x with
  | mk a b i => cases i <;> simp [join,empty]
theorem right_id (x : Stats) : join x empty = x := by
  cases x with
  | mk a b i => cases i <;> simp [join,empty]

theorem associative (x y z : Stats) : join (join x y) z = join x (join y z) := by
  cases x with
  | mk a b i =>
    cases y with
    | mk c d j =>
      cases i <;> cases j <;> simp [join,Nat.add_assoc,Function.comp_def]

theorem append (xs ys : List Member) :
    summarize (xs ++ ys) = join (summarize xs) (summarize ys) := by
  induction xs with
  | nil => exact (left_id _).symm
  | cons a xs ih =>
    change join (single a) (summarize (xs++ys)) = _
    rw [ih,← associative]
    rfl

theorem any_grouping (cs : List (List Member)) :
    merge (cs.map summarize) = summarize cs.flatten := by
  induction cs with
  | nil => rfl
  | cons x cs ih =>
    change join (summarize x) (merge (cs.map summarize)) = _
    rw [ih,List.flatten_cons,append]

theorem census (xs : List Member) : (summarize xs).rows = xs.length ∧
    (summarize xs).missing = xs.count none := by
  induction xs with
  | nil => exact ⟨rfl,rfl⟩
  | cons x xs ih =>
    change (join (single x) (summarize xs)).rows = _ ∧ (join (single x) (summarize xs)).missing = _
    cases x <;> simp [single,join,ih.1,ih.2,Nat.add_comm]

theorem no_gap (xs : List Member) : (summarize xs).first = none ↔ none ∉ xs := by
  induction xs with
  | nil => simp [summarize,empty]
  | cons x xs ih =>
    change (join (single x) (summarize xs)).first = none ↔ _
    cases x <;> simp [join,single,ih]

theorem first_at (xs : List Member) (i : Nat) :
    (summarize xs).first = some i ↔
      ∃ pre post, xs = pre ++ none :: post ∧ none ∉ pre ∧ pre.length = i := by
  constructor
  · induction xs generalizing i with
    | nil => intro h; contradiction
    | cons x xs ih =>
      change (join (single x) (summarize xs)).first = some i → _
      cases x with
      | none =>
        intro h
        exact ⟨[],xs,rfl,by simp,Option.some.inj h⟩
      | some x =>
        simp only [join,single,Option.map_eq_some_iff]
        rintro ⟨j,h,rfl⟩
        obtain ⟨p,q,rfl,g,rfl⟩ := ih j h
        exact ⟨some x::p,q,rfl,by simp [g],by simp [Nat.add_comm]⟩
  · rintro ⟨p,q,rfl,h,rfl⟩
    rw [append]
    simp only [join,(no_gap p).mpr h,(census p).1]
    change Option.map (p.length + ·) (some 0) = _
    rfl

theorem summary_loss :
    ∃ a b, a ≠ b ∧ summarize a = summarize b := by
  exact ⟨[none,none,some []],[none,some [],none],by decide,by decide⟩

inductive Request where
  | inline (x : Member)
  | named (readResult : Member)
  deriving DecidableEq

def resolve : Request → Option Member
  | .inline x => some x
  | .named x => x.map some

def cli (xs : List Member) : Nat × Stats :=
  (if none ∈ xs then 4 else 0,summarize xs)

def rpc (requests : List Request) : Bool × Option Stats :=
  match requests.mapM resolve with
  | none => (true,none)
  | some xs => ((summarize xs).first.isSome,some (summarize xs))

theorem agreement {req : List Request} {xs : List Member}
    (h : req.mapM resolve = some xs) :
    rpc req = (decide ((cli xs).1 = 4),some (cli xs).2) := by
  have q := no_gap xs
  cases hf : (summarize xs).first <;> by_cases he : none ∈ xs <;>
    simp_all [rpc,cli]

theorem inline_read (xs : List Member) :
    (xs.map Request.inline).mapM resolve = some xs := by
  induction xs with
  | nil => rfl
  | cons x xs ih => simp [List.mapM_cons,resolve,ih]

theorem inline_equivalence (xs : List Member) :
    rpc (xs.map Request.inline) = (decide ((cli xs).1 = 4),some (cli xs).2) :=
  agreement (inline_read xs)

theorem named_failure (xs ys : List Request) :
    (xs ++ .named none :: ys).mapM resolve = none := by
  induction xs with
  | nil => rfl
  | cons x xs ih =>
    rw [List.cons_append,List.mapM_cons,ih]
    cases resolve x <;> rfl

theorem no_set (xs ys : List Request) : rpc (xs ++ .named none :: ys) = (true,none) := by
  unfold rpc
  rw [named_failure]

theorem measured_gap (xs ys : List Member) :
    rpc ((xs ++ none::ys).map Request.inline) = (true,some (summarize (xs ++ none::ys))) := by
  rw [inline_equivalence]
  simp [cli]

theorem error_bit_inadequate :
    ∀ f : Bool → Option Stats, ¬ ∀ rs, f (rpc rs).1 = (rpc rs).2 := by
  intro f h
  have a : f true = none := h [.named none]
  have b : f true = some (single none) := h [.inline none]
  rw [a] at b
  contradiction

end Measurement
