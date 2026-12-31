import Contracts
/- Dynamic dependency certificates for a pure render tree. A missing resource is
   an observation. A conditional can pick different subtrees in different stores.
   A caller must bind the same tree, semantics and policy to a cache entry. -/
namespace Reuse
abbrev Bytes := List Nat
abbrev Store := Nat → Option Bytes
inductive Task where
  | emit (b : Bytes)
  | read (key : Nat)
  | join (a b : Task)
  | branch (key : Nat) (test : Option Bytes) (yes no : Task)
  deriving DecidableEq

abbrev Seen := List (Nat × Option Bytes)
abbrev Result := Option Bytes × Seen

def render (s : Store) : Task → Result
  | .emit b => (some b,[])
  | .read k => (s k,[(k,s k)])
  | .join a b =>
    let x := render s a
    let y := render s b
    ((x.1.bind fun l => y.1.map (l ++ ·)),x.2++y.2)
  | .branch k v a b =>
    let x := if s k = v then render s a else render s b
    (x.1,(k,s k)::x.2)

def matchLog (s : Store) (xs : Seen) :=
  xs.all (fun e => decide (s e.1 = e.2))

theorem log_iff {s xs} :
    matchLog s xs = true ↔ ∀ x ∈ xs, s x.1 = x.2 := by
  simp [matchLog,List.all_eq_true]

theorem append {s a b} : matchLog s (a++b) = true ↔ matchLog s a = true ∧ matchLog s b = true := by
  simp [matchLog]

theorem accurate (s : Store) (t : Task) : matchLog s (render s t).2 = true := by
  induction t with
  | emit | read => simp [render,matchLog]
  | join a b l r => exact append.mpr ⟨l,r⟩
  | branch k v a b l r =>
    by_cases h : s k = v <;> simp_all [render,matchLog] <;> assumption

theorem repeatable {s t : Store} (w : Task) (h : matchLog t (render s w).2 = true) :
    render t w = render s w := by
  induction w with
  | emit => rfl
  | read k =>
    have e : t k = s k := (log_iff.mp h) (k,s k) (by simp [render])
    simp [render,e]
  | join a b l r =>
    have pair := append.mp h
    simp only [render,l pair.1,r pair.2]
  | branch k v a b l r =>
    have e : t k = s k := (log_iff.mp h) (k,s k) (by simp [render])
    simp only [render,e]
    by_cases sel : s k = v
    · simp only [render,sel,if_true,matchLog,List.all_cons,Bool.and_eq_true] at h
      simp only [if_pos sel,l h.2]
    · simp only [render,if_neg sel,matchLog,List.all_cons,Bool.and_eq_true] at h
      simp only [if_neg sel,r h.2]

theorem exact_reuse (s t : Store) (w : Task) :
    matchLog t (render s w).2 = true ↔ render t w = render s w := by
  refine ⟨repeatable w,fun h => ?_⟩
  rw [← h]
  exact accurate t w

theorem same_log_iff (s t : Store) (w : Task) :
    (render s w).2 = (render t w).2 ↔ render s w = render t w := by
  constructor
  · intro h
    apply repeatable
    rw [← h]
    exact accurate s w
  · exact congrArg Prod.snd

theorem sufficient (w : Task) : Contracts.Determines (fun s => (render s w).2)
    (fun s => (render s w).1) := fun s t e => congrArg Prod.fst ((same_log_iff s t w).mp e)

theorem portable {s t u : Store} {w : Task} (h : matchLog t (render s w).2 = true)
    (j : matchLog u (render t w).2 = true) : matchLog u (render s w).2 = true := by
  rw [← repeatable w h]
  exact j

def blind : Store := fun _ => none
def present (k : Nat) : Store := fun i => if i = k then some [] else none
def onMiss (k : Nat) := Task.branch k none (.emit [48]) (.emit [49])
def successes (xs : Seen) := xs.filter (fun x => x.2.isSome)

theorem absence_matters (k : Nat) :
    matchLog (present k) (successes (render blind (onMiss k)).2) = true ∧
    (render blind (onMiss k)).1 ≠ (render (present k) (onMiss k)).1 := by
  simp [render,matchLog,present,blind,onMiss,successes]

theorem equal_output_insufficient :
    let w := Task.branch 2 none (.emit [1]) (.emit [1])
    (render blind w).1 = (render (present 2) w).1 ∧
      matchLog (present 2) (render blind w).2 = false := by decide +kernel

theorem fixed_task_essential :
    ¬ Contracts.Determines (fun w => (render blind w).2) (fun w => (render blind w).1) := by
  intro h
  have wrong := h (.emit [0]) (.emit [1]) rfl
  contradiction

def key (ks : List Nat) (s : Store) := ks.map s

theorem omitted_read (ks : List Nat) (k : Nat) (hk : k ∉ ks) :
    ¬ Contracts.Determines (key ks) (fun s => (render s (.read k)).1) := by
  intro h
  have equal : key ks blind = key ks (present k) := by
    apply List.map_congr_left
    intro i hi
    have ne : i ≠ k := fun e => hk (e ▸ hi)
    simp [present,blind,ne]
  have no := h blind (present k) equal
  simp [render,present,blind] at no

theorem key_iff (ks : List Nat) (k : Nat) :
    Contracts.Determines (key ks) (fun s => (render s (.read k)).1) ↔ k ∈ ks := by
  constructor
  · intro h
    exact Classical.byContradiction (fun g => omitted_read ks k g h)
  · intro m s t h
    have q := List.map_inj_left.mp h
    exact q k m

end Reuse
