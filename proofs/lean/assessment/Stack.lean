import Deploy
import Rollout
/- Mandatory requirements travel with a stack, independent of owner selection.
   The final graph has milestones, NOT object creation jobs. The traffic gate is
   later than workload admission. Interning IDs and extracting facts is external. -/
namespace Stack
open Deploy

inductive Demand where
  | launch (d : Need)
  | configBinding
  deriving DecidableEq, Repr
inductive Feature where
  | controller | spreading | probe | traffic | configKey | secretHandle
  deriving DecidableEq, Repr
def requiresOf : Feature → List Demand
  | .controller => [.launch .replicas,.launch .launchPolicy,.launch .rollout]
  | .spreading => [.launch .placement]
  | .probe => [.launch .readiness]
  | .traffic => [.launch .service]
  | .configKey => [.configBinding]
  | .secretHandle => [.launch .credentials]

abbrev Profile := Demand → Bool
def portable : Profile
  | .launch d => shared d
  | .configBinding => false
def residuals (ps : List Profile) (w : List Demand) :=
  w.filter fun q => !(ps.all fun p => p q)
def demands (fs : List Feature) (qs : List Demand) := qs ++ fs.flatMap requiresOf
def blocked (ps : List Profile) (fs : List Feature) (qs : List Demand) :=
  residuals ps (demands fs qs)
variable {fs : List Feature} {qs : List Demand} {ps : List Profile} {q : Demand}

theorem residual_iff :
    q ∈ residuals ps qs ↔ q ∈ qs ∧ ∃ p ∈ ps, p q = false := by
  simp [residuals]

theorem exact_causes : q ∈ blocked ps fs qs ↔
    (q ∈ qs ∨ ∃ f ∈ fs, q ∈ requiresOf f) ∧ ∃ p ∈ ps, p q = false := by
  rw [blocked,residual_iff]
  simp [demands]

theorem whole_path : blocked ps fs qs = [] ↔
    ∀ p ∈ ps, (∀ a ∈ qs, p a = true) ∧
      ∀ f ∈ fs, ∀ a ∈ requiresOf f, p a = true := by
  constructor
  · intro h p hp
    have pos (d) (m : d ∈ qs ∨ ∃ f ∈ fs, d ∈ requiresOf f) : p d = true := by
      cases neg : p d with
      | true => rfl
      | false =>
        have bad : d ∈ blocked ps fs qs := exact_causes.mpr ⟨m,p,hp,neg⟩
        simp [h] at bad
    exact ⟨fun d m => pos d (.inl m), fun f a d b => pos d (.inr ⟨f,a,b⟩)⟩
  · intro ok
    cases h : blocked ps fs qs with
    | nil => rfl
    | cons d ds =>
      have m : d ∈ blocked ps fs qs := h ▸ List.mem_cons_self
      obtain ⟨a,p,hp,neg⟩ := exact_causes.mp m
      have yes := ok p hp
      rcases a with x|⟨f,x,y⟩
      · simp [yes.1 d x] at neg
      · simp [yes.2 f x d y] at neg

theorem cannot_hide {ps' fs' qs'} (h : q ∈ blocked ps fs qs)
    (a : ps ⊆ ps') (b : fs ⊆ fs') (c : qs ⊆ qs') : q ∈ blocked ps' fs' qs' := by
  obtain ⟨d,p,m,n⟩ := exact_causes.mp h
  refine exact_causes.mpr ⟨?_,p,a m,n⟩
  rcases d with x|⟨f,x,y⟩
  · exact .inl (c x)
  · exact .inr ⟨f,b x,y⟩

theorem path_split (xs ys : List Profile) :
    q ∈ blocked (xs ++ ys) fs qs ↔ q ∈ blocked xs fs qs ∨ q ∈ blocked ys fs qs := by
  simp only [exact_causes,List.mem_append]
  grind

theorem feature_cost (f : Feature) : ∃ d ∈ requiresOf f, portable d = false := by
  cases f <;> simp [requiresOf,portable,shared]

theorem no_waiver (m : portable ∈ ps) (occupied : fs ≠ []) (request : List Demand) :
    blocked ps fs request ≠ [] := by
  intro empty
  obtain ⟨f,fmem⟩ := List.exists_mem_of_ne_nil fs occupied
  obtain ⟨d,k,v⟩ := feature_cost f
  have yes := (whole_path.mp empty portable m).2 f fmem d k
  simp [v] at yes

def review (fs : List Feature) (a : Permit) (t : Platform) (s : Config) :=
  if blocked [portable] fs (a.needs.map Demand.launch) = [] then convert a t s else none

theorem review_iff {a t s u} :
    review fs a t s = some u ↔ fs = [] ∧ convert a t s = some u := by
  unfold review
  constructor
  · split
    · rename_i h
      exact fun yes => ⟨Classical.byContradiction (fun f =>
        no_waiver (List.mem_singleton_self portable) f _ h),yes⟩
    · simp
  · rintro ⟨rfl,h⟩
    have pass : blocked [portable] [] (a.needs.map Demand.launch) = [] := by
      apply whole_path.mpr
      intro p hp
      obtain rfl := List.mem_singleton.mp hp
      exact ⟨fun d hd => by
        obtain ⟨x,m,rfl⟩ := List.mem_map.mp hd
        exact needs_preserved h m, by simp⟩
    rw [if_pos pass,h]

def inventory : List Feature := [.controller,.spreading,.probe,.traffic,.configKey,.secretHandle]
theorem eight : blocked [portable] inventory (only.needs.map Demand.launch) =
    [.launch .replicas,.launch .launchPolicy,.launch .rollout,.launch .placement,
     .launch .readiness,.launch .service,.configBinding,.launch .credentials] := by decide

theorem no_candidate (a t s) : review inventory a t s = none := by
  simp [review,no_waiver (ps := [portable]) (by simp) (fs := inventory) (by decide)]

open Rollout
def key (n : Nat) : Key := ⟨.kubernetes,9,n,n⟩
def inputs : List Key := [key 1,key 2,key 3,key 4]
def gates : Plan :=
  ⟨9,inputs,inputs,[⟨1,key 1,key 3,.resource,1⟩,⟨2,key 2,key 3,.resource,2⟩,
    ⟨3,key 3,key 4,.ready,3⟩]⟩
def waves : List Slot := [⟨key 1,0⟩,⟨key 2,0⟩,⟨key 3,1⟩,⟨key 4,2⟩]
theorem schedule : propose gates = some waves := by decide +kernel
theorem feasible : Safe gates waves := proposal_safe schedule
theorem missing_readback (s : List Slot) : Rollout.review gates s [] = false := by
  cases h : Rollout.review gates s [] with
  | false => rfl
  | true =>
    have bad := witness_needed (e := ⟨3,key 3,key 4,.ready,3⟩) h (by decide) (by decide)
    simp at bad

theorem guards_expected : (obligations gates waves).length = 3 := by decide
theorem even_complete (a : Permit) (t : Platform) (s : Config) :
    Rollout.review gates waves (obligations gates waves) = true ∧
      Stack.review inventory a t s = none :=
  ⟨by decide +kernel,no_candidate a t s⟩

end Stack
