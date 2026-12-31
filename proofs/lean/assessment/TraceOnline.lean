import TraceIdentity
import Delivery

/- An executable one-pass implementation of the batch predicate. Its state
   stores the remaining obligations, or an irreversible failure. -/
namespace TraceOnline
open Trace

abbrev Atom := Observation ⊕ Events.Event
abbrev Msg := Row ⊕ Events.Event
abbrev State := Option (List Atom)

local instance : LawfulBEq Atom where
  eq_of_beq := by
    intro a b eq
    cases a <;> cases b
    · exact congrArg Sum.inl (eq_of_beq eq)
    · contradiction
    · contradiction
    · exact congrArg Sum.inr (eq_of_beq eq)
  rfl := by
    intro a
    cases a with
    | inl v => exact BEq.rfl (a := v)
    | inr v => exact BEq.rfl (a := v)

def due (p : Plan) : List Atom :=
  (p.edges.map (Trace.bind p)).map Sum.inl ++ (Events.run p.items .pass).map Sum.inr

def boot (p : Plan) : State :=
  if planCheck p then some (due p) else none

def pay : Msg → Option Atom
  | .inl (.recorded r) => some (.inl r)
  | .inl (.inferred _) => none
  | .inr e => some (.inr e)

def deliver : Atom → Msg
  | .inl r => .inl (.recorded r)
  | .inr e => .inr e

def step (s : State) (m : Msg) : State :=
  match pay m, s with
  | none, _ => s
  | some a, some due => if a ∈ due then some (due.erase a) else none
  | _, _ => none

def scan (s : State) (xs : List Msg) := xs.foldl step s
def finish (s : State) := decide (s = some [])
def monitor (p : Plan) (xs : List Msg) := finish (scan (boot p) xs)

variable {s t : State} {xs ys : List Msg} {rs us : List Atom} {p : Plan}

theorem refuse_step (m : Msg) : step none m = none := by
  cases h : pay m <;> simp [step,h]

theorem refused (xs : List Msg) : scan none xs = none :=
  Delivery.absorbs step none refuse_step xs

theorem append_scan (s : State) (xs ys : List Msg) :
    scan s (xs ++ ys) = scan (scan s xs) ys := List.foldl_append

theorem residual (due : List Atom) (xs : List Msg) (suffix : List Atom) :
    (xs.filterMap pay ++ suffix).Perm due ↔
      ∃ remaining, scan (some due) xs = some remaining ∧ suffix.Perm remaining := by
  induction xs generalizing due with
  | nil =>
    simp [scan]
  | cons m xs ih =>
    rw [show scan (some due) (m::xs) = scan (step (some due) m) xs from rfl]
    cases hp : pay m with
    | none =>
      simpa only [List.filterMap_cons,hp,step] using ih due
    | some a =>
      simp only [List.filterMap_cons,hp,List.cons_append,List.cons_perm_iff_perm_erase,step]
      by_cases ha : a ∈ due
      · simpa only [ha,true_and,if_true] using ih (due.erase a)
      · simp [ha,refused]

theorem conserved (h : scan (some rs) xs = some us) :
    (xs.filterMap pay ++ us).Perm rs :=
  (residual rs xs us).mpr ⟨us,h,List.Perm.refl _⟩

theorem remaining_size (h : scan (some rs) xs = some us) :
    (xs.filterMap pay).length + us.length = rs.length := by
  simpa only [List.length_append] using (conserved h).length_eq

theorem residual_unique (ha : scan (some rs) xs = some us)
    (hb : scan (some rs) ys = some ts) (eq : (xs.filterMap pay).Perm (ys.filterMap pay)) :
    us.Perm ts := by
  apply (List.perm_append_left_iff (xs.filterMap pay)).mp
  exact (conserved ha).trans ((conserved hb).symm.trans (eq.symm.append_right _))

theorem exact (s : State) (xs : List Msg) :
    finish (scan s xs) = true ↔ ∃ r, s = some r ∧ (xs.filterMap pay).Perm r := by
  cases s with
  | none => simp [refused,finish]
  | some r =>
    simp only [finish,decide_eq_true_eq,Option.some.injEq,exists_eq_left']
    rw [← List.append_nil (xs.filterMap pay),residual]
    exact ⟨fun h => ⟨[],h,List.Perm.refl _⟩,fun ⟨_,h,k⟩ => h.trans (congrArg some k.nil_eq.symm)⟩

theorem complete_iff (s : State) (xs ys : List Msg) :
    finish (scan s (xs ++ ys)) = true ↔
      ∃ r, scan s xs = some r ∧ (ys.filterMap pay).Perm r := by
  rw [append_scan,exact]

theorem pay_delivery (rs : List Atom) : (rs.map deliver).filterMap pay = rs := by
  induction rs with
  | nil => rfl
  | cons a rs ih =>
    cases a <;> simp [deliver,pay,ih]

theorem completion (h : scan s xs = some rs) :
    finish (scan s (xs ++ rs.map deliver)) = true :=
  (complete_iff s _ _).mpr ⟨rs,h,by rw [pay_delivery]⟩

theorem hopeless_iff (s : State) (xs : List Msg) :
    scan s xs = none ↔ ∀ ys, finish (scan s (xs ++ ys)) = false := by
  constructor
  · intro h ys
    rw [append_scan,h,refused]
    rfl
  · intro h
    cases hx : scan s xs with
    | none => rfl
    | some r => exact False.elim (Bool.noConfusion ((completion hx).symm.trans (h _)))

theorem no_late_debit (h : finish (scan s xs) = true) (extra : ys.filterMap pay ≠ []) :
    finish (scan s (xs ++ ys)) = false := by
  have he : scan s xs = some [] := of_decide_eq_true h
  apply Bool.eq_false_iff.mpr
  intro eq
  rw [complete_iff,he] at eq
  revert eq
  rintro ⟨r,hr,hperm⟩
  have := Option.some.inj hr
  subst r
  exact extra hperm.eq_nil

def equivalent (s t : State) : Prop :=
  (s = none ∧ t = none) ∨ ∃ a b, s = some a ∧ t = some b ∧ a.Perm b

/- Two states have identical acceptance behavior on all possible suffixes
   precisely if they fail together or owe the same multiset. -/
theorem future_iff (s t : State) :
    (∀ tail, finish (scan s tail) = finish (scan t tail)) ↔ equivalent s t := by
  constructor
  · intro same
    cases s with
    | none =>
      left
      refine ⟨rfl, (hopeless_iff t []).mpr ?_⟩
      intro ys
      rw [← same,refused]
      rfl
    | some a =>
      have h := (exact t (a.map deliver)).mp (by
        rw [← same]
        exact (exact _ _).mpr ⟨a,rfl,by rw [pay_delivery]⟩)
      obtain ⟨b,hb,hp⟩ := h
      rw [pay_delivery] at hp
      exact .inr ⟨a,b,rfl,hb,hp⟩
  · intro h tail
    rcases h with ⟨rfl,rfl⟩ | ⟨a,b,rfl,rfl,hp⟩
    · rfl
    · apply Bool.eq_iff_iff.mpr
      simp only [exact,Option.some.injEq,exists_eq_left']
      exact ⟨fun k => k.trans hp, fun k => k.trans hp.symm⟩

def left {A B : Type} : A ⊕ B → Option A
  | .inl a => some a
  | .inr _ => none

def right {A B : Type} : A ⊕ B → Option B
  | .inl _ => none
  | .inr b => some b

theorem split_stream {A B : Type} (ls : List (A ⊕ B)) :
    ls.Perm ((ls.filterMap left).map Sum.inl ++ (ls.filterMap right).map Sum.inr) := by
  induction ls with
  | nil => exact List.Perm.refl _
  | cons a xs ih =>
    cases a with
    | inl a => exact List.Perm.cons _ ih
    | inr b => exact (List.Perm.cons _ ih).trans List.perm_middle.symm

def decode (xs : List Msg) : Evidence := ⟨xs.filterMap left,xs.filterMap right⟩

theorem project_rows (xs : List Msg) :
    (xs.filterMap pay).filterMap left = observed (decode xs).rows := by
  induction xs with
  | nil => rfl
  | cons a xs ih =>
    cases a with
    | inl row =>
      cases row <;> simp [pay,left,decode,observed,takeRecord,List.filterMap_cons] at ih ⊢ <;> exact ih
    | inr => exact ih

theorem project_events (xs : List Msg) :
    (xs.filterMap pay).filterMap right = (decode xs).events := by
  induction xs with
  | nil => rfl
  | cons a xs ih =>
    cases a with
    | inl row => cases row <;> exact ih
    | inr => exact congrArg (List.cons _) ih

theorem due_rows (p : Plan) :
    (due p).filterMap left = p.edges.map (Trace.bind p) := by
  simp [due,List.filterMap_map,Function.comp_def,left]

theorem due_events (p : Plan) :
    (due p).filterMap right = Events.run p.items .pass := by
  simp [due,List.filterMap_map,Function.comp_def,right]

theorem demultiplex (p : Plan) (xs : List Msg) : (xs.filterMap pay).Perm (due p) ↔
    (observed (decode xs).rows).Perm (p.edges.map (Trace.bind p)) ∧
    (decode xs).events.Perm (Events.run p.items .pass) := by
  constructor
  · intro h
    rw [← project_rows,← project_events,← due_rows,← due_events]
    exact ⟨h.filterMap left,h.filterMap right⟩
  · rintro ⟨hr,he⟩
    rw [← project_rows] at hr
    rw [← project_events] at he
    exact (split_stream _).trans ((hr.map Sum.inl).append (he.map Sum.inr))

theorem streaming_refinement (p : Plan) (xs : List Msg) :
    monitor p xs = accept p (decode xs) := by
  apply Bool.eq_iff_iff.mpr
  rw [monitor,exact,accept_iff,← demultiplex]
  cases h : planCheck p <;> simp [boot,← planCheck_iff,h]

theorem by_chunks (p : Plan) (cs : List (List Msg)) :
    finish (Delivery.pump step (boot p) cs) = accept p (decode cs.flatten) := by
  rw [Delivery.chunk_invariant]
  exact streaming_refinement _ _

theorem complete_budget (h : monitor p xs = true) :
    (xs.filterMap pay).length = p.edges.length + p.items.length * 2 := by
  rw [streaming_refinement] at h
  have hm := (demultiplex p xs).mpr (accept_iff.mp h).2
  rw [hm.length_eq,due,List.length_append,List.length_map,List.length_map,List.length_map]
  rw [Events.run,Events.planTokens,List.length_map,List.length_append,List.length_map,List.length_map]
  omega

end TraceOnline
