import OrchestratorRollout
import Contracts
/- A single-host automatic restart model. The allowance is an explicit
   unreplenished count, not the time-window policy of any service manager. -/
namespace OrchestratorLocal
open Orchestrator

inductive Phase where
  | offline | stopped | warming | admitted
  deriving DecidableEq, Repr

structure State where
  phase : Phase
  allowance : Nat
  deriving DecidableEq, Repr

inductive Input where
  | outage | restore | crash | schedule | healthy | unhealthy | idle
  deriving DecidableEq, Repr

def running (s : State) : Bool := decide (s.phase = .warming ∨ s.phase = .admitted)
def serves (s : State) : Bool := decide (s.phase = .admitted)
def canStart (restart : Bool) (s : State) : Bool :=
  restart && decide (s.phase = .stopped ∧ 0 < s.allowance)

def tick (restart : Bool) (s : State) : Input → State
  | .outage => {s with phase := .offline}
  | .restore => if s.phase = .offline then {s with phase := .stopped} else s
  | .crash => if running s then {s with phase := .stopped} else s
  | .schedule => if canStart restart s then ⟨.warming,s.allowance-1⟩ else s
  | .healthy => if running s then {s with phase := .admitted} else s
  | .unhealthy => if running s then {s with phase := .warming} else s
  | .idle => s

def localStep (restart : Bool) (s t : State) := ∃ i, tick restart s i = t
def location (node : Nat) (s : State) : Option Nat := if serves s then some node else none
def supervisor (node allowance : Nat) (restart : Bool) : System State (Option Nat) :=
  ⟨⟨.admitted,allowance⟩,localStep restart,location node⟩

variable {restart : Bool} {s : State} {xs : List Input}

theorem effective_ready (h : serves s = true) : running s = true :=
  decide_eq_true (Or.inr (of_decide_eq_true h))

theorem fresh_not_ready (h : canStart restart s = true) :
    running (tick restart s .schedule) = true ∧ serves (tick restart s .schedule) = false := by
  simp [tick,h,running,serves]

theorem withdrawal (h : serves s = true) :
    running (tick restart s .unhealthy) = true ∧ serves (tick restart s .unhealthy) = false := by
  rw [tick,if_pos (effective_ready h)]
  exact ⟨rfl,rfl⟩

def runLog (restart : Bool) (s : State) : List Input → List State
  | [] => [s]
  | i::is => s :: runLog restart (tick restart s i) is

theorem no_start_reader :
    ¬ Contracts.Determines
      (fun xs => (runLog true ⟨.admitted,1⟩ xs).map running)
      (fun xs => (runLog true ⟨.admitted,1⟩ xs).map serves) := by
  intro reader
  have wrong := reader [.idle] [.unhealthy] rfl
  contradiction

def debit (restart : Bool) (s : State) (i : Input) :=
  if i = .schedule ∧ canStart restart s then 1 else 0

def starts (restart : Bool) (s : State) : List Input → Nat
  | [] => 0
  | i::is => debit restart s i + starts restart (tick restart s i) is

theorem debit_law (restart : Bool) (s : State) (i : Input) :
    debit restart s i + (tick restart s i).allowance = s.allowance := by
  cases i with
  | schedule =>
    cases h : canStart restart s with
    | false => simp [debit,tick,h]
    | true =>
      have pos := (of_decide_eq_true (Bool.and_eq_true_iff.mp h).2).2
      simp [debit,tick,h]
      omega
  | _ => simp [debit,tick] <;> split <;> rfl

theorem budget (restart : Bool) (s : State) (xs : List Input) :
    starts restart s xs + (xs.foldl (tick restart) s).allowance = s.allowance := by
  induction xs generalizing s with
  | nil => simp [starts]
  | cons i xs ih =>
    rw [starts,List.foldl_cons,Nat.add_assoc,ih,debit_law]

theorem bounded_starts (restart : Bool) (s : State) (xs : List Input) :
    starts restart s xs ≤ s.allowance := Nat.le.intro (budget restart s xs)

def setbacks : Nat → List Input
  | 0 => []
  | n+1 => .schedule :: .crash :: setbacks n

theorem exhausted (n : Nat) :
    (setbacks n).foldl (tick true) ⟨.stopped,n⟩ = ⟨.stopped,0⟩ := by
  induction n with
  | zero => rfl
  | succ n ih =>
    rw [setbacks,List.foldl_cons,List.foldl_cons]
    simpa [tick,canStart,running] using ih

theorem empty_stays (restart : Bool) (xs : List Input) :
    (xs.foldl (tick restart) ⟨.stopped,0⟩).phase = .stopped ∨
    (xs.foldl (tick restart) ⟨.stopped,0⟩).phase = .offline := by
  suffices ∀ s : State, s.allowance = 0 → running s = false →
      (xs.foldl (tick restart) s).phase = .stopped ∨
      (xs.foldl (tick restart) s).phase = .offline from this _ rfl rfl
  induction xs with
  | nil =>
    intro s _ h
    cases s with
    | mk phase a => cases phase <;> simp_all [running]
  | cons i xs ih =>
    intro s zero no
    rw [List.foldl_cons]
    apply ih
    · have h := debit_law restart s i; omega
    · cases i <;> simp [tick,no,zero,canStart] <;> first | rfl | (split <;> first | rfl | exact no)

def Quiet : Input → Prop
  | .schedule | .healthy | .idle => True
  | _ => False

def Available (restart : Bool) (s : State) :=
  running s = true ∨ canStart restart s = true

theorem stable_running {i : Input} (q : Quiet i) (h : running s = true) :
    running (tick restart s i) = true := by
  cases i <;> simp [Quiet] at q <;> simp [tick,h] <;> first | rfl | (split <;> first | rfl | exact h)

theorem stable_ready {i : Input} (q : Quiet i) (h : serves s = true) :
    serves (tick restart s i) = true := by
  have k : s.phase = .admitted := of_decide_eq_true h
  cases i <;> simp [Quiet] at q <;> simp [tick,running,canStart,serves,k]

theorem stable_available {i : Input} (q : Quiet i) (h : Available restart s) :
    Available restart (tick restart s i) := by
  rcases h with live | ok
  · exact .inl (stable_running q live)
  have k : s.phase = .stopped := (of_decide_eq_true (Bool.and_eq_true_iff.mp ok).2).1
  cases i <;> simp [Quiet] at q
  · exact .inl (fresh_not_ready ok).1
  · have off : running s = false := by simp [running,k]
    simp [tick,off,Available,ok]
  · exact .inr ok

theorem activated (h : Available restart s) :
    running (tick restart s .schedule) = true := by
  rcases h with live | ok
  · exact stable_running (by trivial) live
  · exact (fresh_not_ready ok).1

theorem admitted (h : running s = true) :
    serves (tick restart s .healthy) = true := by simp [tick,h,serves]

def Duration (restart : Bool) (input : Nat → Input) (r : Nat → State) : Prop :=
  ∀ i, r (i+1) = tick restart (r i) (input i)

def QuietAfter (input : Nat → Input) (k : Nat) := ∀ j, k ≤ j → Quiet (input j)
def Repeats (input : Nat → Input) (event : Input) := ∀ n, ∃ i, n ≤ i ∧ input i = event

variable {input : Nat → Input} {r : Nat → State} {k : Nat}

theorem preserve_suffix {P : State → Prop} (walk : Duration restart input r)
    (quiet : QuietAfter input k) (guard : ∀ s i, Quiet i → P s → P (tick restart s i))
    {n : Nat} (time : k ≤ n) (base : P (r n)) : ∀ j, n ≤ j → P (r j) := by
  intro j le
  obtain ⟨m,rfl⟩ := Nat.exists_eq_add_of_le le
  clear le
  induction m with
  | zero => exact base
  | succ m ih =>
    rw [Nat.add_succ,walk]
    exact guard _ _ (quiet _ (by omega)) ih

theorem local_convergence (walk : Duration restart input r) (quiet : QuietAfter input k)
    (available : Available restart (r k)) (schedule : Repeats input .schedule)
    (probe : Repeats input .healthy) :
    ∃ n, ∀ j, n ≤ j → serves (r j) = true := by
  obtain ⟨i,hi,ev⟩ := schedule k
  have av := preserve_suffix (P := Available restart) walk quiet
    (fun _ _ => stable_available) (Nat.le_refl k) available i hi
  have live : running (r (i+1)) = true := by rw [walk,ev]; exact activated av
  obtain ⟨j,hj,hp⟩ := probe (i+1)
  have a := preserve_suffix (P := fun s => running s = true) walk quiet
    (fun _ _ => stable_running) (n := i+1) (by omega) live j hj
  have ready : serves (r (j+1)) = true := by rw [walk,hp]; exact admitted a
  exact ⟨j+1,preserve_suffix (P := fun s => serves s = true) walk quiet
    (fun _ _ => stable_ready) (n := j+1) (by omega) ready⟩

theorem no_remote (host allowance : Nat) (restart : Bool) :
    Safe (supervisor host allowance restart) (fun v => v = none ∨ v = some host) := by
  refine invariant_safe (a := supervisor host allowance restart) (P := fun _ => True) trivial (fun _ _ _ _ => trivial) ?_
  intro x _
  change location host x = none ∨ location host x = some host
  unfold location
  split <;> simp

inductive Move : Option Nat → Option Nat → Prop where
  | wait (n) : Move n n
  | leave (n) : Move (some n) none
  | reassign (n) : Move none (some n)

def relocatable (host : Nat) : System (Option Nat) (Option Nat) :=
  ⟨some host,Move,id⟩

theorem movable (a b : Nat) : History (relocatable a) [some a,none,some b] :=
  ⟨[none,some b],.move (.leave a) (.move (.reassign b) (.stop _)),rfl⟩

theorem relocation_impossible {a b : Nat} (ne : b ≠ a) (allowance : Nat) (restart : Bool) :
    ¬ Refines (relocatable a) (supervisor a allowance restart) := by
  intro matchAll
  have outcome := transfer_safety matchAll (no_remote a allowance restart)
    _ (movable a b) (some b) (by simp)
  simp [ne] at outcome

example : (runLog true ⟨.stopped,1⟩ [.schedule,.healthy,.unhealthy]).map serves =
    [false,false,true,false] := by decide +kernel
example : (runLog false ⟨.stopped,2⟩ [.schedule,.healthy]).map serves =
    [false,false,false] := by decide +kernel
example : (runLog true ⟨.offline,4⟩ [.schedule,.healthy,.schedule]).map serves =
    [false,false,false,false] := by decide +kernel
example : ((setbacks 4 ++ [Input.schedule,Input.healthy]).foldl (tick true) ⟨.stopped,4⟩).phase =
    .stopped := by decide +kernel

end OrchestratorLocal
