import Delivery

/- A trace language, independent of the operational fold. Segments carry
   no offsets. Those are reconstructed from the byte lengths. -/
namespace Frames
open Delivery
def packets : Nat → List Bytes → List Msg
  | _, [] => [.finish]
  | i, a::as => .part i a :: packets (i+a.length) as

def Proper (cs : List Bytes) := ∀ c ∈ cs, c ≠ []

def Conforms (cap : Nat) (wire : List Msg) (b : Bytes) :=
  b.length ≤ cap ∧ ∃ cs, Proper cs ∧ wire = packets 0 cs ∧ b = cs.flatten

theorem sound_from {cap : Nat} {xs : List Msg} {pre b : Bytes}
    (h : xs.foldl (step cap) (.active pre) = .done b) :
    ∃ cs, Proper cs ∧ xs = packets pre.length cs ∧ b = pre ++ cs.flatten := by
  induction xs generalizing pre with
  | nil => contradiction
  | cons m xs ih =>
    rw [List.foldl_cons] at h
    cases m with
    | finish =>
      cases xs with
      | nil =>
        change State.done pre = State.done b at h
        cases h
        exact ⟨[],by simp [Proper],rfl,by simp⟩
      | cons a xs =>
        rw [show step cap (.active pre) .finish = .done pre from rfl, after_finish] at h
        contradiction
    | part i a =>
      simp only [step] at h
      split at h
      · rename_i ok
        obtain ⟨cs,valid,rfl,rfl⟩ := ih h
        refine ⟨a::cs,?_,?_,?_⟩
        · simpa [Proper] using And.intro ok.2.1 valid
        · simp [packets,ok.1]
        · simp
      · rw [absorbs _ _ (fun _ => rfl)] at h
        contradiction

theorem complete_from (cap : Nat) (pre : Bytes) (cs : List Bytes)
    (ok : Proper cs) (bound : (pre++cs.flatten).length ≤ cap) :
    (packets pre.length cs).foldl (step cap) (.active pre) = .done (pre ++ cs.flatten) := by
  induction cs generalizing pre with
  | nil => simp [packets,step]
  | cons a cs ih =>
    have ha := ok a (by simp)
    have ht : Proper cs := fun c h => ok c (by simp [h])
    have cost : pre.length + a.length ≤ cap := by simp at bound; omega
    have ih' := ih (pre++a) ht (by simpa using bound)
    simpa [packets,step,ha,cost] using ih'

def check (cap : Nat) (xs : List Msg) (b : Bytes) :=
  decide (xs.foldl (step cap) (.active []) = .done b)

theorem check_iff {cap xs b} : check cap xs b = true ↔ Conforms cap xs b := by
  simp only [check,decide_eq_true_eq]
  constructor
  · intro h
    obtain ⟨cs,v,e,f⟩ := sound_from h
    exact ⟨complete_bound h,cs,v,e,f⟩
  · rintro ⟨c,cs,v,rfl,rfl⟩
    exact complete_from cap [] cs v c

theorem admits_iff {cap : Nat} {b : Bytes} :
    (∃ tr, check cap tr b = true) ↔ b.length ≤ cap := by
  constructor
  · rintro ⟨tr,h⟩
    exact (check_iff.mp h).1
  · intro h
    obtain ⟨tr,e⟩ := deliverable cap b h
    exact ⟨tr,by simp [check,e]⟩

theorem monotone {cap cap' xs b} (h : check cap xs b = true) (le : cap ≤ cap') :
    check cap' xs b = true :=
  check_iff.mpr ⟨Nat.le_trans (check_iff.mp h).1 le,(check_iff.mp h).2⟩

theorem functional {c d t x y} (h : check c t x = true) (g : check d t y = true) :
    x = y := by
  have a := monotone h (Nat.le_max_left c d)
  have b := monotone g (Nat.le_max_right c d)
  simp only [check,decide_eq_true_eq] at a b
  exact State.done.inj (a.symm.trans b)

theorem terminal_once (i : Nat) (cs : List Bytes) :
    (packets i cs).count .finish = 1 := by
  induction cs generalizing i with
  | nil => simp [packets]
  | cons a cs ih => simp [packets,ih]

theorem finished {cap xs b} (ok : check cap xs b = true) : xs.count .finish = 1 := by
  obtain ⟨_,cs,_,rfl,_⟩ := check_iff.mp ok
  exact terminal_once _ _

theorem extension_refused {cap xs b} (ok : check cap xs b = true)
    (m : Msg) (ys : List Msg) (other : Bytes) :
    check cap (xs ++ m::ys) other = false := by
  simp only [check,decide_eq_true_eq] at ok
  unfold check
  rw [List.foldl_append,ok,after_finish]
  rfl

theorem proper_prefix {cap xs ys b} (ok : check cap (xs++ys) b = true) (more : ys ≠ [])
    (other : Bytes) : check cap xs other = false := by
  cases h : check cap xs other with
  | false => rfl
  | true =>
    cases ys with
    | nil => contradiction
    | cons m tail => rw [extension_refused h] at ok; contradiction

def one (b : Bytes) := if b = [] then [.finish] else [Msg.part 0 b,.finish]

theorem one_ok {b : Bytes} {cap} (c : b.length ≤ cap) : check cap (one b) b = true := by
  by_cases z : b = [] <;> simp [check,one,z,step,c]

abbrev Envelope := Nat × Msg
def channel (k : Nat) (s : List Envelope) :=
  (s.filter (fun m => m.1 == k)).map Prod.snd
structure Demand where
  id : Nat
  cap : Nat
  data : Bytes
  deriving DecidableEq

def allStreams (plan : List Demand) (s : List Envelope) : Bool :=
  decide (plan ≠ [] ∧ (plan.map Demand.id).Nodup) &&
  s.all (fun e => (plan.map Demand.id).contains e.1) &&
  plan.all (fun d => check d.cap (channel d.id s) d.data)

theorem multiplex_iff {plan s} :
    allStreams plan s = true ↔
    plan ≠ [] ∧ (plan.map Demand.id).Nodup ∧ (∀ m ∈ s, m.1 ∈ plan.map Demand.id) ∧
    ∀ d ∈ plan, Conforms d.cap (channel d.id s) d.data := by
  simp [allStreams,List.all_eq_true,check_iff,and_assoc]

theorem all_bound {plan s} (ok : allStreams plan s = true) {d} (hd : d ∈ plan) :
    d.data.length ≤ d.cap := ((multiplex_iff.mp ok).2.2.2 d hd).1

theorem all_terminal {plan s} (ok : allStreams plan s = true) {d} (hd : d ∈ plan) :
    (channel d.id s).count .finish = 1 :=
  finished (check_iff.mpr ((multiplex_iff.mp ok).2.2.2 d hd))

theorem channel_swap {a b : Envelope} (h : a.1 ≠ b.1) (xs ys : List Envelope) (k : Nat) :
    channel k (xs ++ a::b::ys) = channel k (xs ++ b::a::ys) := by
  by_cases ha : a.1 = k
  · have hb : b.1 ≠ k := fun e => h (ha.trans e.symm)
    simp [channel,ha,hb]
  · by_cases hb : b.1 = k <;> simp [channel,ha,hb]

theorem independent_swap {a b : Envelope} (h : a.1 ≠ b.1)
    (plan : List Demand) (xs ys : List Envelope) :
    allStreams plan (xs ++ a::b::ys) = allStreams plan (xs ++ b::a::ys) := by
  have same := channel_swap h xs ys
  apply Bool.eq_iff_iff.mpr
  rw [multiplex_iff,multiplex_iff]
  simp only [same]
  simp [or_left_comm, and_comm, and_left_comm]

example : allStreams [⟨1,2,[0,1]⟩,⟨2,0,[]⟩]
    [(1,.part 0 [0]),(2,.finish),(1,.part 1 [1]),(1,.finish)] = true := by decide
example : allStreams [⟨1,0,[]⟩] [(2,.finish),(1,.finish)] = false := by decide
end Frames
