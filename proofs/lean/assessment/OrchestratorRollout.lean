import Orchestrator
/- Reference scheduler and realizability. Old and fresh count admitted slots.
   Pending slots require a later successful check before contributing. -/
namespace OrchestratorRollout
open Orchestrator

variable {p : Intent} {x : Fleet}

def advance (p : Intent) (x : Fleet) : Fleet :=
  if 0 < x.pending then {x with pending := x.pending-1, fresh := x.fresh+1}
  else if active x < p.desired + p.extra ∧ x.fresh + x.pending < p.desired then
    {x with pending := x.pending+1}
  else if 0 < x.old ∧ p.floor < ready x then {x with old := x.old-1}
  else x

theorem implements_step (p : Intent) (x : Fleet) : Step p x (advance p x) := by
  unfold advance
  split
  · exact .admitReady (by assumption)
  · split
    · rename_i h; exact .launch h.1 h.2
    · split
      · rename_i h; exact .retire h.1 h.2
      · exact .idle _

theorem advances (enabled : ∃ y, Step p x y ∧ x ≠ y) : x ≠ advance p x := by
  intro eq
  unfold advance at eq
  split at eq
  · have := congrArg Fleet.fresh eq; simp at this
  · split at eq
    · have := congrArg Fleet.pending eq; simp at this
    · split at eq
      · rename_i h
        have := congrArg Fleet.old eq
        simp only at this
        omega
      · obtain ⟨y,h,diff⟩ := enabled
        cases h <;> first | exact diff rfl | omega

def driven (p : Intent) : Nat → Fleet
  | 0 => initial p
  | i+1 => advance p (driven p i)

theorem legal (p : Intent) : Run p (driven p) :=
  ⟨rfl,fun _ => implements_step _ _⟩

theorem fair (p : Intent) : Fair p (driven p) :=
  fun i enabled => ⟨i,Nat.le_refl _,advances enabled⟩

theorem realizable (h : Feasible p) :
    ∃ r, Run p r ∧ Fair p r ∧ Converges p r :=
  ⟨driven p,legal p,fair p,fair_convergence h (legal p) (fair p)⟩

theorem rank_zero (h : Bounds p x) : rank p x = 0 ↔ x = goal p := by
  cases x
  simp only [Bounds,rank,goal,Fleet.mk.injEq,active,ready] at *
  omega

theorem countdown (h : Feasible p) (i : Nat) :
    rank p (driven p i) = 3 * p.desired - i := by
  induction i with
  | zero => simp [rank,driven,initial]; omega
  | succ i ih =>
    have inv := run_bounds h.1 (legal p) i
    by_cases done : driven p i = goal p
    · have z := (rank_zero inv).mpr done
      have g : driven p (i+1) = goal p := settled (done ▸ (legal p).2 i)
      have := (rank_zero (run_bounds h.1 (legal p) (i+1))).mpr g
      omega
    · have drop := (rank_step inv ((legal p).2 i)).resolve_left
        (advances (enabled h inv done))
      omega

theorem exact_steps (h : Feasible p) (i : Nat) :
    driven p i = goal p ↔ 3 * p.desired ≤ i := by
  rw [← rank_zero (run_bounds h.1 (legal p) i),countdown h]
  omega

def rolling : Intent := ⟨1,1,1⟩
def slot : Intent := ⟨1,0,0⟩
def blocked : Intent := ⟨1,0,1⟩
def seen (p : Intent) := project (model p) ready

def declared (p : Intent) : System Fleet (Nat × Fleet) :=
  ⟨initial p,Step p,fun x => (p.desired,x)⟩

theorem same_request {q : Intent} (h : p.desired = q.desired) :
    Refines (project (declared p) Prod.fst) (project (declared q) Prod.fst) := by
  apply simulation_sound (R := fun _ _ => True)
  exact ⟨trivial,fun _ _ _ => h,fun _ t _ _ _ => ⟨t,.idle _,trivial⟩⟩

theorem launch_equivalent :
    Refines (project (declared rolling) Prod.fst) (project (declared slot) Prod.fst) ∧
    Refines (project (declared slot) Prod.fst) (project (declared rolling) Prod.fst) :=
  ⟨same_request rfl,same_request rfl⟩

theorem witness (p : Intent) :
    History (seen p) [ready (driven p 0),ready (driven p 1),
      ready (driven p 2),ready (driven p 3)] := by
  exact ⟨[driven p 1,driven p 2,driven p 3],
    .move ((legal p).2 0) (.move ((legal p).2 1) (.move ((legal p).2 2) (.stop _))), rfl⟩

theorem rolling_history : History (seen rolling) [1,1,2,1] := witness rolling
theorem slot_history : History (seen slot) [1,0,0,1] := witness slot

theorem no_outage (h : p.floor ≤ p.desired) : Safe (seen p) (fun n => p.floor ≤ n) :=
  invariant_safe (init_bounds h) (fun _ _ => maintains) (fun _ hx => hx.1)

theorem capacity (h : p.floor ≤ p.desired) : Safe (seen p) (fun n => n ≤ p.desired+p.extra) :=
  invariant_safe (init_bounds h) (fun _ _ => maintains) (fun x hx =>
    Nat.le_trans (Nat.le_add_right (ready x) x.pending) hx.2.1)

theorem surge_impossible {S : Type} {host : System S Nat} (single : Safe host (fun n => n ≤ 1)) :
    ¬ Refines (seen rolling) host := by
  intro sim
  have two := transfer_safety sim single _ rolling_history 2 (by simp)
  omega

theorem outage_forbidden {S : Type} {cluster : System S Nat} (floor : Safe cluster (fun n => 1 ≤ n)) :
    ¬ Refines (seen slot) cluster := by
  intro sim
  have zero := transfer_safety sim floor _ slot_history 0 (by simp)
  omega

theorem incomparable : ¬ Refines (seen rolling) (seen slot) ∧
    ¬ Refines (seen slot) (seen rolling) :=
  ⟨surge_impossible (capacity (p := slot) (by decide)),
   outage_forbidden (no_outage (p := rolling) (by decide))⟩

theorem mandatory_gap {r : Nat → Fleet} (walk : Run slot r) (live : Converges slot r) :
    ∃ i, ready (r i) = 0 := by
  apply Classical.byContradiction
  intro gap
  have pos : ∀ i, 0 < ready (r i) :=
    fun i => Nat.pos_of_ne_zero (fun eq => gap ⟨i,eq⟩)
  have old : ∀ i, (r i).old = 1 := by
    intro i
    induction i with
    | zero => rw [walk.1]; rfl
    | succ i ih =>
      have bound := (run_bounds (by decide) walk i).2.1
      have after := pos (i+1)
      have step := walk.2 i
      generalize r (i+1) = y at step after ⊢
      cases step <;> simp only [active,ready,slot] at * <;> omega
  obtain ⟨i,hi⟩ := live
  have k := old i
  rw [hi i (Nat.le_refl _)] at k
  contradiction

theorem stalled_is_fair : Run blocked (driven blocked) ∧ Fair blocked (driven blocked) ∧
    ¬ Converges blocked (driven blocked) := by
  refine ⟨legal _,fair _,?_⟩
  have fixpoint : ∀ i, driven blocked i = initial blocked := by
    intro i
    induction i with
    | zero => rfl
    | succ i ih => rw [driven,ih]; rfl
  rintro ⟨i,hi⟩
  have q := hi i (Nat.le_refl _)
  rw [fixpoint] at q
  contradiction

example : (List.range 4).map (fun i => ready (driven rolling i)) = [1,1,2,1] := by decide +kernel
example : (List.range 4).map (fun i => ready (driven slot i)) = [1,0,0,1] := by decide +kernel
example : driven ⟨6,2,6⟩ 18 = ⟨0,0,6⟩ := by decide +kernel

end OrchestratorRollout
