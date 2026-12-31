import Witness
/- A replay matches the entire typed input and recovers every gate, including
   negative reviews. Equality here is structural, not authentication. -/
namespace Replay
open Assurance

deriving instance DecidableEq for Trace.Plan
deriving instance DecidableEq for Plan
deriving instance DecidableEq for Evidence

def vector (p : Plan) (e : Evidence) : List Bool :=
  [Machine.page p.stack p.term p.cut e.shown e.flags,
   readOK e.shown p.binary e.receiver,
   decide ((Codec.read .json p.trace.source).bind Codec.threshold = some e.shown),
   decide (Routes.execute p.cap p.fee .json (route p) p.trace.source = some e.candidate),
   Ledger.grade p.ledger e.entries e.candidate Ledger.faithful,
   Frames.check p.credit e.frames e.candidate,
   flight p e,
   Commit.accept (goal p) e.journal e.installed,
   decide (p.ledger.run = p.trace.run ∧ p.ledger.owner = p.trace.scope.issuer ∧ p.hold = false)]

structure Record where
  plan : Plan
  evidence : Evidence
  checks : List Bool
  verdict : Bool
  deriving DecidableEq

def make (p : Plan) (e : Evidence) : Record := ⟨p,e,vector p e,verify p e⟩
def recheck (p : Plan) (e : Evidence) (r : Record) :=
  decide (p = r.plan) && decide (e = r.evidence) &&
    decide (r.checks = vector p e) && decide (r.verdict = r.checks.all id)

variable {p q : Plan} {e f : Evidence} {r : Record}
theorem checks_exact (p : Plan) (e : Evidence) : (vector p e).all id = verify p e := by
  simp only [vector,verify,List.all_cons,List.all_nil,Bool.and_true,Bool.and_assoc,id_eq]

theorem iff_record : recheck p e r = true ↔ r = make p e := by
  simp only [recheck,Bool.and_eq_true_iff,decide_eq_true_eq]
  constructor
  · rcases r with ⟨q,f,v,d⟩
    simp only
    rintro ⟨⟨⟨rfl,rfl⟩,rfl⟩,rfl⟩
    rw [checks_exact]
    rfl
  · rintro rfl
    exact ⟨⟨⟨rfl,rfl⟩,rfl⟩,(checks_exact p e).symm⟩

theorem repeatable (p : Plan) (e : Evidence) : recheck p e (make p e) = true :=
  iff_record.mpr rfl

theorem binding (h : recheck p e r = true) (g : recheck q f r = true) : p = q ∧ e = f := by
  have eq := (iff_record.mp h).symm.trans (iff_record.mp g)
  exact ⟨congrArg Record.plan eq,congrArg Record.evidence eq⟩

theorem altered_plan (diff : p ≠ q) (e f : Evidence) : recheck p e (make q f) = false :=
  Bool.eq_false_iff.mpr fun h => diff (binding h (repeatable q f)).1

theorem altered_evidence (diff : e ≠ f) (p q : Plan) : recheck p e (make q f) = false :=
  Bool.eq_false_iff.mpr fun h => diff (binding h (repeatable q f)).2

theorem recorded_ok (h : recheck p e r = true) : r.verdict = verify p e := by
  rw [iff_record.mp h]
  rfl

theorem valid_receipt (h : recheck p e r = true) :
    r.verdict = true ↔ (∃ d, Basis p d e.shown) ∧ Realizes p e := by
  rw [recorded_ok h,reflected]

theorem explains_negative (h : recheck p e r = true) :
    r.verdict = false ↔ false ∈ r.checks := by
  rw [iff_record.mp h]
  change verify p e = false ↔ false ∈ vector p e
  rw [← checks_exact]
  simp

theorem trace_agreement (h : verify p e = true) (g : verify q e = true) :
    TraceIdentity.SamePlan p.trace q.trace := by
  have tr : ∀ a, verify a e = true → Trace.accept a.trace (history e) = true := by
    intro a ok
    obtain ⟨⟨_,x⟩,b⟩ := (reflected ..).mp ok
    exact Trace.accept_iff.mpr ⟨x.population,b.directed,b.attempts⟩
  exact TraceIdentity.identifiable (tr p h) (tr q g)

theorem lost_hold (h : verify p e = true) :
    let q := {p with hold := true}
    (make p e).evidence.installed = (make q e).evidence.installed ∧
    (make p e).verdict ≠ (make q e).verdict := by
  refine ⟨rfl,?_⟩
  change verify p e ≠ verify {p with hold := true} e
  rw [h,hold_blocks rfl]
  decide

theorem no_artifact_decision :
    ¬ Contracts.Determines (fun r : Plan × Evidence => r.2.installed)
      (fun r => verify r.1 r.2) := by
  intro h
  exact (lost_hold Witness.acceptance).2
    (h (Witness.good,Witness.goodLog) ({Witness.good with hold := true},Witness.goodLog) rfl)

theorem negative_replays (e : Evidence) :
    let r := make Witness.wrong e
    recheck Witness.wrong e r = true ∧ r.verdict = false :=
  ⟨repeatable _ _,Witness.no_rescue e⟩

theorem change_control (n cap : Nat) : (n < cap) = (n + 0 < cap) := rfl
end Replay
