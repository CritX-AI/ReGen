import Std

/- A discrete controller model. Counts describe only the chosen rollout
   policy and active slots. Steps have no wall-clock duration. -/
namespace Orchestrator

structure System (S O : Type) where
  initial : S
  step : S → S → Prop
  observe : S → O

inductive Walk {S : Type} (step : S → S → Prop) : S → List S → Prop where
  | stop (s : S) : Walk step s []
  | move {s u : S} {rest : List S} :
      step s u → Walk step u rest → Walk step s (u::rest)

variable {S T O V : Type} {a : System S O} {b : System T O}

def History (sys : System S O) (log : List O) : Prop :=
  ∃ tail, Walk sys.step sys.initial tail ∧
    (sys.initial :: tail).map sys.observe = log

def Refines (impl : System S O) (spec : System T O) : Prop :=
  ∀ log, History impl log → History spec log

def Safe (sys : System S O) (predicate : O → Prop) : Prop :=
  ∀ log, History sys log → ∀ o ∈ log, predicate o

structure Simulation (impl : System S O) (spec : System T O) (R : S → T → Prop) : Prop where
  starts : R impl.initial spec.initial
  agrees : ∀ s t, R s t → impl.observe s = spec.observe t
  matchesStep : ∀ s t u, R s t → impl.step s u → ∃ v, spec.step t v ∧ R u v

theorem simulate_walk {R : S → T → Prop} (h : Simulation a b R) {s t tail}
    (path : Walk a.step s tail) (rel : R s t) :
    ∃ ys, Walk b.step t ys ∧ ys.map b.observe = tail.map a.observe := by
  induction path generalizing t with
  | stop => exact ⟨[],.stop _,rfl⟩
  | @move s u rest step _ ih =>
    obtain ⟨v,hv,uv⟩ := h.matchesStep _ _ _ rel step
    obtain ⟨ys,hy,eq⟩ := ih uv
    exact ⟨v::ys,.move hv hy,by simp [eq,h.agrees _ _ uv]⟩

theorem simulation_sound {R : S → T → Prop} (h : Simulation a b R) : Refines a b := by
  rintro _ ⟨tail,path,rfl⟩
  obtain ⟨ys,hy,eq⟩ := simulate_walk h path h.starts
  exact ⟨ys,hy,by simp [eq,h.agrees _ _ h.starts]⟩

theorem transfer_safety {P : O → Prop} (h : Refines a b) (safe : Safe b P) :
    Safe a P := fun xs hx => safe xs (h xs hx)

def project (sys : System S O) (f : O → V) : System S V :=
  ⟨sys.initial,sys.step,f ∘ sys.observe⟩

theorem projected_iff (f : O → V) {ys} :
    History (project a f) ys ↔ ∃ xs, History a xs ∧ xs.map f = ys := by
  constructor
  · rintro ⟨tail,path,rfl⟩
    exact ⟨_,⟨tail,path,rfl⟩,List.map_map⟩
  · rintro ⟨_,⟨tail,path,rfl⟩,rfl⟩
    exact ⟨tail,path,by rw [List.map_map]; rfl⟩

theorem weaken (h : Refines a b) (f : O → V) : Refines (project a f) (project b f) := by
  intro ys hy
  obtain ⟨xs,hx,eq⟩ := (projected_iff _).mp hy
  exact (projected_iff _).mpr ⟨xs,h xs hx,eq⟩

theorem invariant {P : S → Prop} {rel : S → S → Prop} {initial tail}
    (base : P initial) (kept : ∀ s t, P s → rel s t → P t)
    (path : Walk rel initial tail) : ∀ s ∈ initial::tail, P s := by
  induction path with
  | stop => simpa
  | move h _ ih =>
    intro x hx
    rcases List.mem_cons.mp hx with rfl | m
    · exact base
    · exact ih (kept _ _ base h) _ m

theorem invariant_safe {P : S → Prop} {Q : O → Prop} (base : P a.initial)
    (kept : ∀ s t, P s → a.step s t → P t)
    (observe : ∀ s, P s → Q (a.observe s)) : Safe a Q := by
  rintro _ ⟨tail,path,rfl⟩ o ho
  obtain ⟨x,hx,rfl⟩ := List.mem_map.mp ho
  exact observe x (invariant base kept path x hx)

structure Intent where
  desired : Nat
  extra : Nat
  floor : Nat
  deriving DecidableEq, Repr

structure Fleet where
  old : Nat
  pending : Nat
  fresh : Nat
  deriving DecidableEq, Repr

def ready (x : Fleet) := x.old + x.fresh
def active (x : Fleet) := ready x + x.pending
def initial (p : Intent) : Fleet := ⟨p.desired,0,0⟩
def goal (p : Intent) : Fleet := ⟨0,0,p.desired⟩

inductive Step (p : Intent) : Fleet → Fleet → Prop where
  | idle (x) : Step p x x
  | launch {x} (space : active x < p.desired + p.extra)
      (need : x.fresh + x.pending < p.desired) :
      Step p x {x with pending := x.pending+1}
  | admitReady {x} (tested : 0 < x.pending) :
      Step p x {x with pending := x.pending-1, fresh := x.fresh+1}
  | retire {x} (old : 0 < x.old) (spare : p.floor < ready x) :
      Step p x {x with old := x.old-1}

def Bounds (p : Intent) (x : Fleet) : Prop :=
  p.floor ≤ ready x ∧ active x ≤ p.desired + p.extra ∧
    x.fresh + x.pending ≤ p.desired ∧ x.old ≤ p.desired

def Feasible (p : Intent) := p.floor ≤ p.desired ∧ (p.floor < p.desired ∨ 0 < p.extra)

def model (p : Intent) : System Fleet Fleet := ⟨initial p,Step p,id⟩

variable {p : Intent} {x y : Fleet}

theorem init_bounds (h : p.floor ≤ p.desired) : Bounds p (initial p) := by
  simp [Bounds,initial,active,ready,h]

theorem maintains (h : Bounds p x) (step : Step p x y) : Bounds p y := by
  cases step <;> simp only [Bounds,active,ready] at * <;> omega

theorem bounded_fleet (h : p.floor ≤ p.desired) : Safe (model p) (Bounds p) :=
  invariant_safe (init_bounds h) (fun _ _ => maintains) (fun _ hx => hx)

theorem enabled (policy : Feasible p) (h : Bounds p x) (notDone : x ≠ goal p) :
    ∃ y, Step p x y ∧ x ≠ y := by
  by_cases a : 0 < x.pending
  · exact ⟨_,.admitReady a,fun eq => by
      have hh := congrArg Fleet.fresh eq
      simp at hh⟩
  by_cases b : 0 < x.old ∧ p.floor < ready x
  · exact ⟨_,.retire b.1 b.2,fun eq => by
      have hh := congrArg Fleet.old eq
      simp only at hh
      omega⟩
  have grow : active x < p.desired+p.extra ∧ x.fresh+x.pending < p.desired := by
    cases x
    simp only [Feasible,Bounds,ready,active,goal,Fleet.mk.injEq,ne_eq] at *
    omega
  exact ⟨_,.launch grow.1 grow.2,fun eq => by
    have hh := congrArg Fleet.pending eq
    simp at hh⟩

def rank (p : Intent) (x : Fleet) :=
  x.old + (p.desired-x.fresh) + (p.desired-(x.pending+x.fresh))

theorem rank_step (h : Bounds p x) (step : Step p x y) :
    x = y ∨ rank p y + 1 = rank p x := by
  cases step with
  | idle => exact .inl rfl
  | _ => right; simp only [Bounds,rank] at *; omega

theorem settled (step : Step p (goal p) y) : y = goal p := by
  cases step <;> simp [goal] at * <;> omega

def Run (p : Intent) (r : Nat → Fleet) : Prop :=
  r 0 = initial p ∧ ∀ i, Step p (r i) (r (i+1))

def Fair (p : Intent) (r : Nat → Fleet) : Prop :=
  ∀ i, (∃ t, Step p (r i) t ∧ r i ≠ t) → ∃ j, i ≤ j ∧ r j ≠ r (j+1)

def Converges (p : Intent) (r : Nat → Fleet) :=
  ∃ i, ∀ j, i ≤ j → r j = goal p

variable {r : Nat → Fleet}

theorem run_bounds (h : p.floor ≤ p.desired) (walk : Run p r) (i : Nat) :
    Bounds p (r i) := by
  induction i with
  | zero => rw [walk.1]; exact init_bounds h
  | succ i ih => exact maintains ih (walk.2 i)

theorem rank_mono (h : p.floor ≤ p.desired) (walk : Run p r)
    {i j : Nat} (le : i ≤ j) : rank p (r j) ≤ rank p (r i) := by
  obtain ⟨k,rfl⟩ := Nat.exists_eq_add_of_le le
  clear le
  induction k with
  | zero => exact Nat.le_refl _
  | succ k ih =>
    have u := rank_step (run_bounds h walk (i+k)) (walk.2 (i+k))
    rcases u with same | less
    · rw [Nat.add_succ,← same]; exact ih
    · exact Nat.le_trans (Nat.le_of_lt (Nat.lt_of_succ_le (Nat.le_of_eq less))) ih

theorem reaches_goal (okay : Feasible p) (walk : Run p r) (fair : Fair p r) :
    ∃ i, r i = goal p := by
  suffices ∀ n : Nat, ∀ k, rank p (r k) = n → ∃ i, r i = goal p from this _ 0 rfl
  intro n
  induction n using Nat.strongRecOn with
  | ind n ih =>
    intro k eq
    by_cases h : r k = goal p
    · exact ⟨k,h⟩
    obtain ⟨j,le,changed⟩ := fair k (enabled okay (run_bounds okay.1 walk k) h)
    have drop := (rank_step (run_bounds okay.1 walk j) (walk.2 j)).resolve_left changed
    have bound := rank_mono okay.1 walk le
    exact ih _ (by show rank p (r (j+1)) < n; omega) (j+1) rfl

theorem fair_convergence (okay : Feasible p) (walk : Run p r) (fair : Fair p r) :
    Converges p r := by
  obtain ⟨i,hi⟩ := reaches_goal okay walk fair
  refine ⟨i,?_⟩
  intro j le
  obtain ⟨k,rfl⟩ := Nat.exists_eq_add_of_le le
  clear le
  induction k with
  | zero => exact hi
  | succ k ih =>
    have st := walk.2 (i+k)
    rw [ih] at st
    exact settled st

theorem stalling (h : 0 < p.desired) :
    Run p (fun _ => initial p) ∧ ¬ Converges p (fun _ => initial p) := by
  refine ⟨⟨rfl,fun _ => .idle _⟩,?_⟩
  rintro ⟨i,hi⟩
  have diff := congrArg Fleet.old (hi i (Nat.le_refl _))
  simp [initial,goal] at diff
  omega

end Orchestrator
