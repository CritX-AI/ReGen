import Deploy
import OrchestratorLocal
/- Assign explicit hypothetical policies to launch records. No runtime policy
   is inferred from a Pod, a Nix expression or a Quadlet generated unit. -/
namespace OrchestratorBridge
open Orchestrator OrchestratorRollout

structure Subject where
  config : Deploy.Config
  policy : Intent

def view (x : Subject) : System Fleet (Option Deploy.Launch × Nat) :=
  ⟨initial x.policy,Step x.policy,fun s => (Deploy.project x.config,ready s)⟩

def launchOnly (x : Subject) := project (view x) Prod.fst

def preserves (source target : Subject) := Refines (view target) (view source)

variable {a : Deploy.Permit} {i : Deploy.Platform} {s u : Deploy.Config} {x y z : Subject}

theorem transitive (first : preserves x y) (second : preserves y z) : preserves x z :=
  fun log h => first log (second log h)

theorem static_projection (h : preserves x y) :
    Refines (launchOnly y) (launchOnly x) := weaken h Prod.fst

theorem ready_projection (h : preserves x y) :
    Refines (seen y.policy) (seen x.policy) := weaken h Prod.snd

theorem static_history (h : Deploy.project x.config = Deploy.project y.config) :
    Refines (launchOnly x) (launchOnly y) := by
  apply simulation_sound (R := fun _ _ => True)
  exact ⟨trivial,fun _ _ _ => h,fun _ t _ _ _ => ⟨t,.idle _,trivial⟩⟩

theorem same_policy (h : Deploy.convert a i s = some u) (p : Intent) :
    preserves ⟨s,p⟩ ⟨u,p⟩ := by
  unfold preserves
  apply simulation_sound (R := Eq)
  refine ⟨rfl,?_,?_⟩
  · intro l r e
    change (Deploy.project u,ready l) = (Deploy.project s,ready r)
    rw [e,(Deploy.same_launch h).2.1]
  · intro l r t eq step
    subst r
    exact ⟨t,step,rfl⟩

theorem projection_gap (h : Deploy.convert a i s = some u) :
    Refines (launchOnly ⟨s,rolling⟩) (launchOnly ⟨u,slot⟩) ∧
    Refines (launchOnly ⟨u,slot⟩) (launchOnly ⟨s,rolling⟩) ∧
    ¬ preserves ⟨s,rolling⟩ ⟨u,slot⟩ ∧ ¬ preserves ⟨u,slot⟩ ⟨s,rolling⟩ := by
  have eq := (Deploy.same_launch h).2.1
  exact ⟨static_history eq,static_history eq.symm,
         fun k => incomparable.2 (ready_projection k),
         fun k => incomparable.1 (ready_projection k)⟩

theorem no_launch_decision (h : Deploy.convert a i s = some u) :
    ¬ Contracts.Determines (fun y : Subject => Deploy.project y.config)
       (fun y => preserves ⟨s,rolling⟩ y) := by
  intro reader
  have eq := reader ⟨u,rolling⟩ ⟨u,slot⟩ rfl
  exact (projection_gap h).2.2.1 (eq.mp (same_policy h rolling))

theorem reject_rollout (required : Deploy.Need.rollout ∈ a.needs) (t : Deploy.Platform)
    (tail : List Deploy.Platform) : Deploy.travel a (t::tail) s = none :=
  Deploy.no_route required rfl _ _ _

theorem reject_migration (required : Deploy.Need.placement ∈ a.needs) (t : Deploy.Platform)
    (tail : List Deploy.Platform) : Deploy.travel a (t::tail) s = none :=
  Deploy.no_route required rfl _ _ _

theorem reject_readiness (required : Deploy.Need.readiness ∈ a.needs) (t : Deploy.Platform)
    (tail : List Deploy.Platform) : Deploy.travel a (t::tail) s = none :=
  Deploy.no_route required rfl _ _ _

end OrchestratorBridge
