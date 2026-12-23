import Assurance
import Exchange
/- Bridge to both original 94-byte fixtures and adversarial evidence.
   The observing collector is outside these theorems. -/
namespace Witness
open Assurance Codec

def task (d : Doc) : Plan :=
  ⟨Machine.case975,1,2,Trace.singleton 18 (json d),
   ⟨18,1,toml d,[⟨1,toml d⟩],[]⟩,[],0,188,94,false,false⟩

def good := task sample
def wrong := task rounded
def goodLog := canonical good 1

theorem byte_binding :
    good.trace.source = Exchange.exactSrc ∧ (goal good).payload = Exchange.exactDst ∧
    wrong.trace.source = Exchange.zeroSrc ∧ (goal wrong).payload = Exchange.zeroDst := by
  decide +kernel

theorem basis (mode : Bool) : Basis {good with binary := mode} sample 1 := by
  have g := (CodecGrammar.valid_iff _).mp valid_sample
  refine ⟨g.1,g.2,rfl,rfl,threshold_sample,(Machine.page_iff.mp Machine.corrected_page).2.1,
     by change Machine.space good.term ≤ good.stack; decide +kernel,
     by change Routes.cost good.fee sample .json (route good) ≤ good.cap; decide +kernel,
     by change good.ledger.bytes.length ≤ good.credit; decide +kernel,?_,?_,?_,rfl,rfl,rfl⟩
  · intro _
    exact (Exact.fits_iff _).mp (by decide +kernel)
  · exact Trace.singleton_valid _ _ (by decide +kernel)
  · change good.ledger.parts ≠ [] ∧ (good.ledger.parts.map Ledger.Piece.id).Nodup ∧
      good.ledger.parts.flatMap Ledger.Piece.data = good.ledger.bytes
    decide +kernel

theorem acceptance : verify good goodLog = true := canonical_valid (basis false)
theorem binary_acceptance :
    verify {good with binary := true} (canonical {good with binary := true} 1) = true :=
  canonical_valid (basis true)

theorem no_rescue (e : Evidence) : verify wrong e = false := by
  apply wrong_source valid_rounded rfl threshold_rounded
  intro h
  have a : Machine.Meaning Machine.case975 1 :=
    (Machine.page_iff.mp Machine.corrected_page).2.1
  have q : (0 : Int) = 1 := Machine.deterministic h a
  contradiction

theorem conversion_compatible :
    agrees wrong.trace.source (goal wrong).payload = true ∧ ¬∃ e, verify wrong e = true := by
  refine ⟨agrees_rounded,?_⟩
  rintro ⟨e,h⟩
  rw [no_rescue] at h
  contradiction

theorem cap_tight (p : Plan) (ok : p.trace.source = good.trace.source)
    (via : p.via = []) (low : p.cap < 188 + p.fee) : ¬∃ e, verify p e = true := by
  rw [feasible_iff]
  rintro ⟨d,z,a⟩
  have h := json_inj ((CodecGrammar.valid_iff _).mpr ⟨a.lex,a.parse⟩) valid_sample
    (a.src.symm.trans ok)
  subst d
  have cost := a.cost
  rw [route,via] at cost
  have h0 : Routes.cost 0 sample .json ([] ++ [.toml]) = 188 := by decide +kernel
  have shift := Routes.fee_shift 0 p.fee sample .json ([] ++ [.toml])
  rw [Nat.zero_add,h0] at shift
  omega

theorem paid_mode_refuses (e : Evidence) :
    verify {good with fee := 1} e = false := by
  have b : ¬ ∃ x, verify {good with fee := 1} x = true :=
    cap_tight _ rfl rfl (by decide +kernel)
  exact Bool.eq_false_iff.mpr (fun h => b ⟨e,h⟩)

theorem logs_rechunk {p : Plan} {e : Evidence} (ok : verify p e = true)
    (cs : List (List TraceOnline.Msg)) (h : cs.flatten = e.log.flatten) :
    verify p {e with log := cs} = true := by
  have eq : flight p {e with log := cs} = flight p e := by
    rw [online,online]
    simp only [history,h]
  unfold verify at ok ⊢
  rw [eq]
  exact ok

theorem interruption_after (p : Plan) (e : Evidence) (h : verify p e = true) (n : Nat) :
    verify p {e with journal := e.journal ++ List.replicate n .interrupt} = true := by
  obtain ⟨d,r⟩ := (reflected ..).mp h
  have c : Commit.accept (goal p) e.journal e.installed = true :=
    decide_eq_true (And.intro r.journal r.installed)
  have f := (of_decide_eq_true (Commit.durable_receipt c n)).1
  exact (reflected ..).mpr ⟨d,r.comparison,r.receiver,r.candidate,r.accounted,r.wire,
                            r.directed,r.attempts,f,r.installed⟩

theorem changed_candidate {p : Plan} {e : Evidence} (h : verify p e = true)
    (t : Bytes) (diff : t ≠ e.candidate) :
    verify p {e with candidate := t} = false := by
  apply Bool.eq_false_iff.mpr
  intro fresh
  exact diff (unique_outcome fresh h).2.2.1

theorem no_progress_if_held (p : Plan) (h : p.hold = true) :
    ¬ ∃ d z, Basis p d z := by
  rw [← feasible_iff]
  rintro ⟨e,he⟩
  rw [hold_blocks h] at he
  contradiction

set_option maxHeartbeats 6000000
set_option maxRecDepth 8192
example : verify good goodLog = true := by decide +kernel
example : verify wrong (canonical wrong 0) = false := by decide +kernel
example : verify good {goodLog with flags := [false,true,true,true,false,false]} = false := by decide +kernel
example : verify good {goodLog with receiver := .integer 0} = false := by decide +kernel
example : verify good {goodLog with frames := []} = false := by decide +kernel
example : verify good {goodLog with frames := goodLog.frames ++ [.finish]} = false := by decide +kernel
example : verify good {goodLog with log := []} = false := by decide +kernel
example : verify good {goodLog with journal := goodLog.journal.dropLast} = false := by decide +kernel
example : verify good {goodLog with installed := ⟨19,goodLog.candidate⟩} = false := by decide +kernel
example : verify {good with credit := 93} goodLog = false := by decide +kernel
example : verify {good with cap := 187} goodLog = false := by decide +kernel
example : verify {good with stack := 1} goodLog = false := by decide +kernel
example : verify {good with hold := true} goodLog = false := by decide +kernel
example : verify {good with via := [.toml,.json]} goodLog = true := by decide +kernel
end Witness
