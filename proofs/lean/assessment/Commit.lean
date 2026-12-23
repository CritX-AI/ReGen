import Std
/- Abstract generation journal for a single transaction. An interruption loses
   unflushed data. Stable bytes can be rechecked. A returned receipt is durable.
   This is a declared storage model, not an operating system specification. -/
namespace Commit
structure Image where
  run : Nat
  payload : List Nat
  deriving DecidableEq, Repr
inductive Command where
  | stage (x : Image)
  | expose
  | flush
  | inspect (readback : Image)
  | ack (run : Nat)
  | interrupt
  deriving DecidableEq, Repr
inductive Phase where
  | prior | staged | live | stable | seen | released | bad
  deriving DecidableEq, Repr
open Command Phase

def recover : Phase → Phase
  | .prior | .staged | .live => .prior
  | .stable | .seen => .stable
  | .released => .released
  | .bad => .bad

def step (goal : Image) (s : Phase) : Command → Phase
  | .interrupt => recover s
  | .stage x => if s = .prior ∧ x = goal then .staged else .bad
  | .expose => if s = .staged then .live else .bad
  | .flush => if s = .live then .stable else .bad
  | .inspect x => if s = .stable ∧ x = goal then .seen else .bad
  | .ack n => if s = .seen ∧ n = goal.run then .released else .bad

def exec (g : Image) (xs : List Command) := xs.foldl (step g) prior
def durable (old goal : Image) : Phase → Image
  | stable | seen | released => goal
  | _ => old
def read (old goal : Image) : Phase → Image
  | live | stable | seen | released => goal
  | _ => old

def recipe (g : Image) : Phase → List Command
  | .prior | .bad => []
  | .staged => [stage g]
  | .live => [stage g,expose]
  | .stable => [stage g,expose,flush]
  | .seen => [stage g,expose,flush,inspect g]
  | .released => [stage g,expose,flush,inspect g,ack g.run]

def accept (g : Image) (xs : List Command) (disk : Image) :=
  decide (exec g xs = released ∧ disk = g)

theorem crash_idempotent (s : Phase) : recover (recover s) = recover s := by cases s <;> rfl
theorem crash_read (old g : Image) (s : Phase) : read old g (recover s) = durable old g s := by
  cases s <;> rfl
theorem crash_durable (old g : Image) (s : Phase) : durable old g (recover s) = durable old g s := by
  cases s <;> rfl

theorem bad_absorbs (g : Image) (xs : List Command) : xs.foldl (step g) bad = bad := by
  induction xs with
  | nil => rfl
  | cons c xs ih => cases c <;> simp [step,recover,ih]

theorem prefix_safe {g xs ys disk} (h : accept g (xs ++ ys) disk = true) :
    exec g xs ≠ bad := by
  intro b
  simp only [accept,decide_eq_true_eq,exec,List.foldl_append] at h
  rw [show xs.foldl (step g) prior = bad from b,bad_absorbs] at h
  cases h.1

theorem recovery_sublist (g : Image) (s : Phase) :
    (recipe g (recover s)).Sublist (recipe g s) := by
  cases s <;> simp [recipe,recover]

theorem step_sublist (g : Image) (s : Phase) (c : Command) :
    (recipe g (step g s c)).Sublist (recipe g s ++ [c]) := by
  cases c with
  | interrupt => exact (recovery_sublist g s).trans (List.sublist_append_left ..)
  | _ =>
    simp only [step]
    split
    · rename_i h
      first | obtain ⟨rfl,rfl⟩ := h | subst s
      exact List.Sublist.refl _
    · exact List.nil_sublist _

theorem evidence (g : Image) (xs : List Command) :
    (recipe g (exec g xs)).Sublist xs := by
  suffices ∀ (s : Phase) (past : List Command), (recipe g s).Sublist past →
      (recipe g (xs.foldl (step g) s)).Sublist (past ++ xs) from
    this prior [] (List.Sublist.refl _)
  induction xs with
  | nil => intro s past h; simpa
  | cons c xs ih =>
    intro s past h
    have q := (step_sublist g s c).trans (h.append_right [c])
    simpa using ih _ _ q

theorem ordered {g xs disk} (h : accept g xs disk = true) :
    [stage g, expose, flush, inspect g, ack g.run].Sublist xs := by
  have a := evidence g xs
  rw [(of_decide_eq_true h).1] at a
  exact a

theorem lower_bound {g xs disk} (h : accept g xs disk = true) : 5 ≤ xs.length :=
  (ordered h).length_le

theorem read_after_ack {g xs disk} (h : accept g xs disk = true) (old : Image) :
    disk = g ∧ durable old g (exec g xs) = g ∧ read old g (recover (exec g xs)) = g := by
  obtain ⟨ok,rfl⟩ := of_decide_eq_true h
  rw [ok]
  exact ⟨rfl,rfl,rfl⟩

theorem unique_goal {g g' : Image} {xs disk} (a : accept g xs disk = true)
    (b : accept g' xs disk = true) : g = g' :=
  (of_decide_eq_true a).2.symm.trans (of_decide_eq_true b).2

theorem durable_receipt {g xs disk} (ok : accept g xs disk = true) (n : Nat) :
    accept g (xs ++ List.replicate n interrupt) disk = true := by
  induction n with
  | zero => simpa
  | succ n ih =>
    obtain ⟨e,d⟩ := of_decide_eq_true ih
    rw [List.replicate_succ',← List.append_assoc]
    simp only [accept,decide_eq_true_eq,exec,List.foldl_append,List.foldl_cons,List.foldl_nil] at *
    rw [e]
    exact ⟨rfl,d⟩

def resume (g : Image) : Phase → List Command
  | .released | .bad => []
  | .stable | .seen => [inspect g,ack g.run]
  | _ => recipe g released

theorem finish_after_interrupt (g : Image) (s : Phase) (ok : s ≠ bad) :
    (resume g s).foldl (step g) (recover s) = released := by
  cases s <;> simp_all [resume,recipe,step,recover]

theorem progress {g xs} (ok : exec g xs ≠ bad) :
    ∃ ys, ys.length ≤ 5 ∧ accept g (xs ++ interrupt::ys) g = true := by
  refine ⟨resume g (exec g xs),?_,?_⟩
  · cases exec g xs <;> simp [resume,recipe]
  · apply decide_eq_true
    rw [exec,List.foldl_append,List.foldl_cons]
    exact ⟨finish_after_interrupt g _ ok,rfl⟩

theorem feasible (g : Image) : accept g (recipe g released) g = true := by
  simp [accept,exec,recipe,step]

theorem stale_read {g disk : Image} (neq : disk ≠ g) (xs : List Command) :
    accept g xs disk = false := by simp [accept,neq]

theorem visibility_blind (old g : Image) :
    read old g live = read old g released ∧ recover live ≠ recover released := by
  exact ⟨rfl,by decide⟩

example : accept ⟨4,[1]⟩ [stage ⟨4,[1]⟩, expose, flush, inspect ⟨4,[1]⟩, interrupt, ack 4]
    ⟨4,[1]⟩ = false := by decide
example : accept ⟨4,[1]⟩ [stage ⟨4,[1]⟩, expose, flush, interrupt, inspect ⟨4,[1]⟩, ack 4]
    ⟨4,[1]⟩ = true := by decide
end Commit
