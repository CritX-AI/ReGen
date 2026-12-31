import Codec
/- An inductive reference grammar and a derivation of the iterative recognizer.
   The production for a nested value combines two complete derivations. The
   recognizer uses no derivation trees, search, backtracking or syntax depth cap. -/
namespace CodecGrammar
open Codec

inductive Phrase : Goal → Doc → Prop where
 | empty {c} : Phrase (.first c) []
 | first {c xs} : Phrase (.next c) xs → Phrase (.first c) xs
 | key {k ks xs} : k ∉ ks → Phrase (.assign (.object (k::ks))) xs →
     Phrase (.next (.object ks)) (.text k :: xs)
 | entry {xs} : Phrase (.value .array) xs → Phrase (.next .array) xs
 | assign {c xs} : Phrase (.value c) xs → Phrase (.assign c) (.assign :: xs)
 | string {c s xs} : Phrase (.done c) xs → Phrase (.value c) (.text s :: xs)
 | atom {c a s xs} : scalar (a::s) = true → Phrase (.done c) xs →
     Phrase (.value c) (.atom a s :: xs)
 | vector {c xs ys} : Phrase (.first .array) xs → Phrase (.done c) ys →
     Phrase (.value c) (.arr :: (xs ++ .endA :: ys))
 | object {c xs ys} : Phrase (.first (.object [])) xs → Phrase (.done c) ys →
     Phrase (.value c) (.obj :: (xs ++ .endO :: ys))
 | stop {c} : Phrase (.done c) []
 | more {c xs} : Phrase (.next c) xs → Phrase (.done c) (.sep :: xs)

abbrev Cont := Doc → Prop
def eat (q : Goal) (k : Cont) (d : Doc) : Prop :=
  ∃ x y, d = x ++ y ∧ Phrase q x ∧ k y

def closedBy (b : Tok) (k : Cont) (d : Doc) : Prop := ∃ xs, d = b::xs ∧ k xs

theorem eat_first (c : Container) (k : Cont) (d : Doc) :
    eat (.first c) k d ↔ k d ∨ eat (.next c) k d := by
  constructor
  · rintro ⟨x,y,rfl,h,t⟩
    cases h with
    | empty => exact .inl t
    | first a => exact .inr ⟨_,_,rfl,a,t⟩
  · rintro (t | ⟨x,y,rfl,h,t⟩)
    · exact ⟨[],_,rfl,.empty,t⟩
    · exact ⟨x,y,rfl,.first h,t⟩

theorem eat_done (c : Container) (k : Cont) (d : Doc) :
    eat (.done c) k d ↔ k d ∨ closedBy .sep (eat (.next c) k) d := by
  constructor
  · rintro ⟨x,y,rfl,h,t⟩
    cases h with
    | stop => exact .inl t
    | more a => exact .inr ⟨_,rfl,_,_,rfl,a,t⟩
  · rintro (t | ⟨d,rfl,x,y,rfl,h,t⟩)
    · exact ⟨[],_,rfl,.stop,t⟩
    · exact ⟨_,y,rfl,.more h,t⟩

theorem eat_key (ks : List Bytes) (k : Cont) (d : Doc) :
    eat (.next (.object ks)) k d ↔
      ∃ s r, d = .text s :: r ∧ s ∉ ks ∧ eat (.assign (.object (s::ks))) k r := by
  constructor
  · rintro ⟨x,y,rfl,h,t⟩
    cases h with
    | key n a => exact ⟨_,_,rfl,n,_,_,rfl,a,t⟩
  · rintro ⟨s,r,rfl,n,x,y,rfl,h,t⟩
    exact ⟨_,y,rfl,.key n h,t⟩

theorem eat_entry (k : Cont) (d : Doc) :
    eat (.next .array) k d ↔ eat (.value .array) k d := by
  constructor
  · rintro ⟨x,y,rfl,h,t⟩
    cases h with
    | entry a => exact ⟨_,_,rfl,a,t⟩
  · rintro ⟨x,y,rfl,h,t⟩
    exact ⟨_,_,rfl,.entry h,t⟩

theorem eat_assign (c : Container) (k : Cont) (d : Doc) :
    eat (.assign c) k d ↔ closedBy .assign (eat (.value c) k) d := by
  constructor
  · rintro ⟨x,y,rfl,h,t⟩
    cases h with
    | assign a => exact ⟨_,rfl,_,_,rfl,a,t⟩
  · rintro ⟨r,rfl,x,y,rfl,h,t⟩
    exact ⟨_,_,rfl,.assign h,t⟩

def expand (c : Container) (k : Cont) (xs : Doc) : Tok → Prop
 | .text _ => eat (.done c) k xs
 | .atom a s => scalar (a::s) = true ∧ eat (.done c) k xs
 | .arr => eat (.first .array) (closedBy .endA (eat (.done c) k)) xs
 | .obj => eat (.first (.object [])) (closedBy .endO (eat (.done c) k)) xs
 | _ => False

theorem eat_value (c : Container) (k : Cont) (xs : Doc) (t : Tok) :
    eat (.value c) k (t::xs) ↔ expand c k xs t := by
  constructor
  · rintro ⟨a,b,e,h,z⟩
    cases h with
    | string g =>
      simp only [List.cons_append,List.cons.injEq] at e
      rcases e with ⟨rfl,rfl⟩
      exact ⟨_,_,rfl,g,z⟩
    | atom ok g =>
      simp only [List.cons_append,List.cons.injEq] at e
      rcases e with ⟨rfl,rfl⟩
      exact ⟨ok,_,_,rfl,g,z⟩
    | vector u v | object u v =>
      simp only [List.cons_append,List.cons.injEq,List.append_assoc] at e
      rcases e with ⟨rfl,rfl⟩
      exact ⟨_,_,rfl,u,_,rfl,_,_,rfl,v,z⟩
  · cases t <;> simp only [expand]
    case text =>
      rintro ⟨x,y,rfl,h,t⟩
      exact ⟨_,_,rfl,.string h,t⟩
    case atom =>
      rintro ⟨g,x,y,rfl,h,t⟩
      exact ⟨_,_,rfl,.atom g h,t⟩
    case arr =>
      rintro ⟨x,b,rfl,u,z,rfl,y,r,rfl,v,k⟩
      exact ⟨_,r,by simp,.vector u v,k⟩
    case obj =>
      rintro ⟨x,b,rfl,u,z,rfl,y,r,rfl,v,k⟩
      exact ⟨_,r,by simp,.object u v,k⟩
    all_goals exact False.elim

def owner : Goal → Container
 | .first c | .next c | .assign c | .value c | .done c => c

def close : Container → Tok
 | .array => .endA
 | .object _ => .endO

def tailOk (c : Container) : Stack → Cont
 | [] => fun d => c ≠ .array ∧ d = []
 | q::rest => closedBy (close c) (eat q (tailOk (owner q) rest))

def whole : Stack → Cont
 | [] => fun _ => False
 | q::rest => eat q (tailOk (owner q) rest)

def nextOk (s : Option Stack) (xs : Doc) := ∃ u, s = some u ∧ whole u xs
theorem next_some (s : Stack) (xs : Doc) : nextOk (some s) xs ↔ whole s xs := by
  simp [nextOk]
theorem next_none (xs : Doc) : ¬ nextOk none xs := by simp [nextOk]

theorem value_derivative (c : Container) (r : Stack) (t : Tok) (xs : Doc) :
    eat (.value c) (tailOk c r) (t::xs) ↔ nextOk (valueStep c r t) xs := by
  rw [eat_value]
  cases t <;> simp only [expand,valueStep,next_some,next_none,whole,owner,tailOk,close]
  split <;> simp_all [next_some,next_none,whole,owner]

theorem tail_object (a b : List Bytes) (r : Stack) : tailOk (.object a) r = tailOk (.object b) r := by
  cases r <;> simp [tailOk,close]

theorem member_derivative (c : Container) (r : Stack) (t : Tok) (xs : Doc) :
    eat (.next c) (tailOk c r) (t::xs) ↔ nextOk (memberStep c r t) xs := by
  cases c with
  | array => rw [eat_entry]; exact value_derivative _ _ _ _
  | object ks =>
    rw [eat_key]
    cases t <;> simp [memberStep,next_none,and_assoc]
    split <;> simp_all [next_some,next_none,whole,owner]
    exact iff_of_eq (congrArg (fun z => eat _ z xs) (tail_object _ _ r))

theorem close_derivative (c : Container) (r : Stack) (t : Tok) (xs : Doc) :
    tailOk c r (t::xs) ↔ closes c t = true ∧ whole r xs := by
  cases r with
  | nil => simp [tailOk,whole]
  | cons => cases c <;> cases t <;> simp [tailOk,whole,closedBy,closes,close]


theorem closing_not_member {c : Container} {t : Tok} (h : closes c t = true)
    (r : Stack) : memberStep c r t = none := by
  cases c <;> cases t <;> first | rfl | contradiction

theorem derivative (s : Stack) (t : Tok) (xs : Doc) :
    whole s (t::xs) ↔ nextOk (step s t) xs := by
  cases s with
  | nil => simp [whole,step,next_none]
  | cons q r =>
    cases q with
    | first c =>
      change eat (.first c) (tailOk c r) (t::xs) ↔ _
      rw [eat_first,close_derivative,member_derivative,step]
      split
      · rename_i h
        rw [closing_not_member h]
        simp [next_none,next_some,h]
      · simp_all
    | next c => exact member_derivative c r t xs
    | value c => exact value_derivative c r t xs
    | assign c =>
      simp only [whole,owner,eat_assign,closedBy]
      cases t <;> simp [step,next_some,next_none,whole,owner]
    | done c =>
      change eat (.done c) (tailOk c r) (t::xs) ↔ _
      rw [eat_done,close_derivative]
      unfold closedBy
      cases t <;> simp [step,next_some,whole,owner,closes]
      all_goals cases c <;> simp [next_some,next_none,whole,owner]

theorem val_nonempty (c : Container) : ¬ Phrase (.value c) [] := by
  intro h; cases h

theorem next_nonempty (c : Container) : ¬ Phrase (.next c) [] := by
  intro h
  cases h with
  | entry a => exact val_nonempty _ a

theorem eat_nil (q : Goal) (k : Cont) : eat q k [] ↔ Phrase q [] ∧ k [] := by
  simp [eat,and_assoc]

def fresh : Goal → Prop
 | .first (.object ks) => ks = []
 | _ => True

def invariant (s : Stack) := ∀ g ∈ s, fresh g

theorem invariant_cons (g : Goal) (r : Stack) :
    invariant (g :: r) ↔ fresh g ∧ invariant r := by
  simp [invariant]

theorem value_fresh {s r : Stack} {c : Container} {t : Tok} (hr : invariant r)
    (e : valueStep c r t = some s) : invariant s := by
  cases t <;> simp only [valueStep] at e
  all_goals try split at e
  all_goals first | contradiction | (cases e; simp [invariant_cons,fresh,hr])

theorem member_fresh {s r : Stack} {c : Container} {t : Tok} (hr : invariant r)
    (e : memberStep c r t = some s) : invariant s := by
  cases c with
  | array => exact value_fresh (c:=.array) (t:=t) hr e
  | object ks =>
    cases t <;> simp only [memberStep] at e
    all_goals try split at e
    all_goals first | contradiction | (cases e; simp [invariant_cons,fresh,hr])

theorem step_fresh {s r : Stack} {t : Tok} (hr : invariant r)
    (e : step r t = some s) : invariant s := by
  cases r with
  | nil => contradiction
  | cons q r =>
    obtain ⟨_,h⟩ := (invariant_cons q r).mp hr
    cases q with
    | first c =>
      rw [step] at e
      split at e
      · cases e; exact h
      · exact member_fresh h e
    | next c => exact member_fresh (c:=c) (t:=t) h e
    | value c => exact value_fresh (c:=c) (t:=t) h e
    | assign c | done c =>
      cases t <;> simp only [step] at e
      all_goals try split at e
      all_goals first | contradiction | (cases e; simp [invariant_cons,fresh,h])

theorem final_iff (s : Stack) (hs : invariant s) :
    whole s [] ↔ accepting s = true := by
  cases s with
  | nil => simp [whole,accepting]
  | cons q r =>
    have h := ((invariant_cons q r).mp hs).1
    cases r with
    | cons => cases q <;> simp [whole,eat_nil,tailOk,closedBy,accepting]
    | nil =>
      cases q with
      | first c =>
        cases c with
        | array => simp [whole,eat_nil,owner,tailOk,accepting]
        | object ks =>
          change ks = [] at h
          subst ks
          simp [whole,eat_nil,owner,tailOk,accepting,Phrase.empty]
      | next c => simp [whole,eat_nil,next_nonempty,accepting]
      | assign c =>
        have a : ¬ Phrase (.assign c) [] := by intro g; cases g
        simp [whole,eat_nil,a,accepting]
      | value c => simp [whole,eat_nil,val_nonempty,accepting]
      | done c => cases c <;> simp [whole,eat_nil,owner,tailOk,accepting,Phrase.stop]

theorem run_iff (s : Stack) (d : Doc) (hs : invariant s) :
    whole s d ↔ (run s d).any accepting = true := by
  induction d generalizing s with
  | nil => exact final_iff _ hs
  | cons t xs ih =>
    rw [derivative,run]
    cases e : step s t with
    | none => simp [next_none]
    | some u =>
      rw [next_some]
      exact ih u (step_fresh hs e)

theorem grammar_iff (d : Doc) :
    grammar d = true ↔ Phrase (.first (.object [])) d := by
  have inv : invariant initial := by simp [initial,invariant,fresh]
  unfold grammar
  rw [← run_iff _ _ inv]
  simp [whole,initial,eat,owner,tailOk]

theorem valid_iff (d : Doc) :
    valid d = true ↔ lexical d = true ∧ Phrase (.first (.object [])) d := by
  simp only [valid,Bool.and_eq_true,grammar_iff]

theorem certificate (s t : Bytes) :
    agrees s t = true ↔ ∃ d : Doc, lexical d = true ∧ Phrase (.first (.object [])) d ∧
      s = json d ∧ t = toml d := by
  simp only [pair_iff,valid_iff,and_assoc]


theorem unique_witness {s t : Bytes} (h : agrees s t = true) :
    ∃ d : Doc, lexical d = true ∧ Phrase (.first (.object [])) d ∧
      s = json d ∧ t = toml d ∧ ∀ e : Doc, valid e = true → (json e = s ∨ toml e = t) → e = d := by
  obtain ⟨d,a,b,rfl,rfl⟩ := (certificate s t).mp h
  have v := (valid_iff d).mpr ⟨a,b⟩
  refine ⟨d,a,b,rfl,rfl,?_⟩
  intro e w h
  exact h.elim (json_inj w v) (toml_inj w v)

theorem run_append (s : Stack) (xs ys : Doc) :
    run s (xs ++ ys) = (run s xs).bind (fun z => run z ys) := by
  induction xs generalizing s with
  | nil => rfl
  | cons t xs ih =>
    simp only [List.cons_append,run]
    cases step s t with
    | none => rfl
    | some u => exact ih u

theorem stuck {s : Stack} {xs : Doc} (bad : run s xs = none) (ys : Doc) :
    run s (xs ++ ys) = none := by rw [run_append,bad]; rfl

theorem duplicate {s : Doc} {k : Bytes} {ks : List Bytes} {r : Stack}
    (here : run initial s = some (.next (.object ks) :: r))
    (seen : k ∈ ks) (tail : Doc) : valid (s ++ .text k :: tail) = false := by
  simp [valid,grammar,run_append,here,run,step,memberStep,seen]

end CodecGrammar
