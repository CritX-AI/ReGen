import CodecGrammar
/- A parser stack guard with exact success conditions. Peak counts open
   containers below the root. It does not bound physical bytes allocated. -/
namespace CodecDepth
open Codec

def depth (s : Stack) := s.length - 1

def lastDepth (i : Nat) : Doc → Nat
 | [] => i
 | t::ts => lastDepth (change i t) ts

def peak (i : Nat) : Doc → Nat
 | [] => i
 | t::ts => max i (peak (change i t) ts)

theorem peak_initial (i : Nat) (d : Doc) : i ≤ peak i d := by
  cases d <;> simp [peak] <;> omega

theorem movement (i : Nat) (t : Tok) : i ≤ change i t + 1 ∧ change i t ≤ i + 1 := by
  cases t <;> simp [change] <;> omega

theorem peak_budget (i : Nat) (d : Doc) :
    2 * peak i d ≤ d.length + i + lastDepth i d := by
  induction d generalizing i with
  | nil => simp [peak,lastDepth]; omega
  | cons t ts ih =>
    have h := ih (change i t)
    have init := peak_initial (change i t) ts
    have mv := movement i t
    rw [peak,lastDepth,List.length_cons]
    omega

theorem value_delta {r s : Stack} {c : Container} {t : Tok}
    (h : valueStep c r t = some s) : depth s = change r.length t := by
  cases t <;> simp only [valueStep] at h
  all_goals try split at h
  all_goals first | contradiction | (cases h; simp [depth,change])

theorem member_delta {r s : Stack} {c : Container} {t : Tok}
    (h : memberStep c r t = some s) : depth s = change r.length t := by
  cases c with
  | array => exact value_delta (c:=.array) h
  | object ks =>
    cases t <;> simp only [memberStep] at h
    all_goals try split at h
    all_goals first | contradiction | (cases h; simp [depth,change])

theorem close_delta {t : Tok} {c : Container} (h : closes c t = true) (r : Stack) :
    depth r = change r.length t := by
  cases t <;> cases c <;> first | contradiction | rfl

theorem stack_delta {r s : Stack} {t : Tok} (h : step r t = some s) :
    depth s = change (depth r) t := by
  cases r with
  | nil => contradiction
  | cons q r =>
    change depth s = change r.length t
    cases q with
    | first c =>
      rw [step] at h
      split at h
      · cases h; exact close_delta (c:=c) (by assumption) _
      · exact member_delta h
    | next c => exact member_delta (c:=c) h
    | value c => exact value_delta (c:=c) h
    | assign c =>
      cases t <;> simp only [step] at h
      all_goals first | contradiction | (cases h; simp [depth,change])
    | done c =>
      cases t <;> simp only [step] at h
      case sep => cases h; simp [depth,change]
      all_goals split at h
      all_goals first | contradiction | (cases h; exact close_delta (c:=c) (by assumption) _)

theorem final_depth {s u : Stack} {d : Doc} (h : run s d = some u) :
    depth u = lastDepth (depth s) d := by
  induction d generalizing s with
  | nil => cases h; rfl
  | cons t ts ih =>
    rw [run,Option.bind_eq_some_iff] at h
    obtain ⟨mid,hm,hu⟩ := h
    rw [lastDepth,← stack_delta hm]
    exact ih hu

theorem balanced {d : Doc} (h : valid d = true) : lastDepth 0 d = 0 := by
  have g : grammar d = true := ((Bool.and_eq_true _ _).mp h).2
  unfold grammar at g
  cases e : run initial d with
  | none => simp [e] at g
  | some s =>
    have ok : accepting s = true := by simpa [e] using g
    have z : depth s = 0 := by
      unfold accepting at ok
      split at ok <;> first | rfl | contradiction
    exact (final_depth e).symm.trans z

theorem twice_peak {d : Doc} (h : valid d = true) : 2 * peak 0 d ≤ d.length := by
  simpa [balanced h] using peak_budget 0 d

theorem frame_bound (f : Format) (d : Doc) : d.length < (frame f d).length := by
  have h := wire_bound f 0 d
  cases f <;> simp [frame,json,toml] <;> omega

theorem symbol_bound {f : Format} {b : Bytes} {d : Doc} (h : Codec.read f b = some d) :
    2 * peak 0 d ≤ d.length ∧ d.length < b.length := by
  obtain ⟨g,rfl⟩ := (read_iff _ _ _).mp h
  exact ⟨twice_peak g,frame_bound _ _⟩

/- Guard every visited stack, including the final one. Refusal carries no
   continuation or partial document. -/
def guarded (cap : Nat) (s : Stack) : Doc → Option Stack
 | [] => if depth s ≤ cap then some s else none
 | t::ts =>
   if depth s ≤ cap then (step s t).bind fun u => guarded cap u ts else none

theorem guard_exact (cap : Nat) (s : Stack) (d : Doc) :
    guarded cap s d = if peak (depth s) d ≤ cap then run s d else none := by
  induction d generalizing s with
  | nil => rfl
  | cons t ts ih =>
    simp only [guarded,peak,run,Nat.max_le]
    by_cases ok : depth s ≤ cap
    · simp only [ok,true_and,if_true]
      cases e : step s t with
      | none => simp
      | some mid =>
        rw [← stack_delta e]
        exact ih _
    · simp [ok]

theorem guarded_progress {cap : Nat} {s u : Stack} {d : Doc}
    (h : guarded cap s d = some u) :
    run s d = some u ∧ peak (depth s) d ≤ cap := by
  rw [guard_exact] at h
  split at h
  · exact ⟨h,by assumption⟩
  · contradiction

theorem prefix_bound {cap : Nat} {s u : Stack} {x y : Doc}
    (h : guarded cap s (x ++ y) = some u) :
    ∃ mid, guarded cap s x = some mid ∧ depth mid ≤ cap ∧ guarded cap mid y = some u := by
  induction x generalizing s with
  | nil =>
    have g := (guarded_progress h).2
    have hh := Nat.le_trans (peak_initial (depth s) y) g
    exact ⟨s,by simp [guarded,hh],hh,h⟩
  | cons t ts ih =>
    rw [List.cons_append,guarded] at h
    split at h
    · rename_i ok
      rw [Option.bind_eq_some_iff] at h
      obtain ⟨m,e,f⟩ := h
      obtain ⟨n,k,take,rest⟩ := ih f
      exact ⟨n,by simpa [guarded,ok,e] using k,take,rest⟩
    · contradiction

def limited (cap : Nat) (f : Format) (b : Bytes) : Option Doc := do
 let d ← raw (unframe f b)
 if lexical d && (guarded cap initial d).any accepting && frame f d == b then some d else none

theorem limited_view (cap : Nat) (f : Format) (b : Bytes) :
    limited cap f b = (Codec.read f b).bind (fun d => if peak 0 d ≤ cap then some d else none) := by
  unfold limited Codec.read
  cases raw (unframe f b) with
  | none => rfl
  | some d =>
    have z : depth initial = 0 := rfl
    change (if lexical d && (guarded cap initial d).any accepting && frame f d == b then
              some d else none) =
      (if valid d && frame f d == b then some d else none).bind
        (fun x => if peak 0 x ≤ cap then some x else none)
    rw [guard_exact,z]
    by_cases h : peak 0 d ≤ cap
    · rw [if_pos h]
      unfold valid grammar
      split <;> simp [h]
    · rw [if_neg h]
      by_cases good : (valid d && frame f d == b) = true
      · rw [if_pos good]; simp [h]
      · rw [if_neg good]; simp

theorem limited_iff (cap : Nat) (f : Format) (b : Bytes) (d : Doc) :
    limited cap f b = some d ↔ Codec.read f b = some d ∧ peak 0 d ≤ cap := by
  rw [limited_view,Option.bind_eq_some_iff]
  constructor
  · rintro ⟨x,g,w⟩
    split at w
    · cases w; exact ⟨g,by assumption⟩
    · contradiction
  · rintro ⟨g,p⟩
    exact ⟨d,g,by simp [p]⟩

theorem monotone {a b : Nat} {f : Format} {w : Bytes} {d : Doc}
    (ok : limited a f w = some d) (larger : a ≤ b) : limited b f w = some d := by
  obtain ⟨h,g⟩ := (limited_iff _ _ _ _).mp ok
  exact (limited_iff _ _ _ _).mpr ⟨h,Nat.le_trans g larger⟩

theorem enough (cap : Nat) (f : Format) (w : Bytes) (h : w.length ≤ 2*cap + 1) :
    limited cap f w = Codec.read f w := by
  rw [limited_view]
  cases e : Codec.read f w with
  | none => rfl
  | some d =>
    have g := symbol_bound e
    have p : peak 0 d ≤ cap := by omega
    simp [p]

theorem invalid_stays_invalid {f : Format} {b : Bytes} (h : Codec.read f b = none) (cap : Nat) :
    limited cap f b = none := by rw [limited_view,h]; rfl

theorem both_formats (d : Doc) (h : valid d = true) (cap : Nat) :
    limited cap .json (json d) = limited cap .toml (toml d) := by
  have l : Codec.read .json (json d) = some d := read_frame .json _ h
  have r : Codec.read .toml (toml d) = some d := read_frame .toml _ h
  rw [limited_view,limited_view,l,r]


/- For every k, both formats have an admitted document of depth exactly k.
   The first nesting level is an array containing the empty string. -/
open CodecGrammar

def chain : Nat → Doc
 | 0 => [.text []]
 | n+1 => .arr :: (chain n ++ [.endA])

def tower (n : Nat) : Doc := [.text [118],.assign] ++ chain n

theorem chain_lexical (n : Nat) (tail : Doc) (h : lexical tail = true) :
    lexical (chain n ++ tail) = true := by
  induction n generalizing tail with
  | zero => exact h
  | succ n ih =>
    rw [chain,List.cons_append,List.append_assoc]
    exact ih (.endA :: tail) h

theorem tower_lexical (n : Nat) : lexical (tower n) = true :=
  show lexical (chain n) = true from by simpa using chain_lexical n [] rfl

theorem chain_phrase (n : Nat) (c : Container) : Phrase (.value c) (chain n) := by
  induction n generalizing c with
  | zero => exact .string .stop
  | succ n ih => exact .vector (.first (.entry (ih .array))) .stop

theorem tower_valid (n : Nat) : valid (tower n) = true :=
  (valid_iff _).mpr ⟨tower_lexical n,
    .first (.key (k:=[118]) (by simp) (.assign (chain_phrase _ _)))⟩

theorem chain_depth (n k : Nat) (tail : Doc) :
    peak k (chain n ++ tail) = max (k+n) (peak k tail) := by
  induction n generalizing k tail with
  | zero => simp [chain,peak,change]
  | succ n ih =>
    simp only [chain,List.cons_append,List.append_assoc,List.nil_append]
    rw [peak,change,ih,peak,change,Nat.add_sub_cancel]
    omega

theorem tower_depth (n : Nat) : peak 0 (tower n) = n := by
  have g : peak 0 (chain n) = n := by simpa [peak] using chain_depth n 0 []
  simp [tower,peak,change,g]

theorem chain_size (n k : Nat) (f : Format) (tail : Doc) :
    (wire f k (chain n ++ tail)).length = 2*n+2 + (wire f k tail).length := by
  induction n generalizing k tail with
  | zero => simp [chain,wire,emit,change]; omega
  | succ n ih =>
    simp only [chain,List.cons_append,List.append_assoc,List.nil_append]
    rw [wire,List.length_append,change,ih,wire,List.length_append,change,Nat.add_sub_cancel]
    simp only [emit,List.length_cons,List.length_nil]
    omega

theorem tower_size (n : Nat) (f : Format) : (frame f (tower n)).length = 2*n+9 := by
  have g : (wire f 0 (chain n)).length = 2*n+2 := by simpa [wire] using chain_size n 0 f []
  cases f <;> simp [frame,json,toml,tower,wire,emit,change,g] <;> omega

theorem exact_threshold (n cap : Nat) (f : Format) :
    limited cap f (frame f (tower n)) = some (tower n) ↔ n ≤ cap := by
  simp only [limited_iff,read_frame _ _ (tower_valid n),tower_depth,true_and]

theorem over_cap (n cap : Nat) (f : Format) (h : cap < n) :
    limited cap f (frame f (tower n)) = none := by
  rw [limited_view,read_frame _ _ (tower_valid n)]
  simp [tower_depth,Nat.not_le.mpr h]

theorem one_beyond (cap : Nat) (f : Format) :
    ∃ b : Bytes, b.length = 2*cap+11 ∧ limited cap f b = none ∧
      limited (cap+1) f b = some (tower (cap+1)) := by
  exact ⟨frame f (tower (cap+1)),by rw [tower_size]; omega,
    over_cap _ _ _ (Nat.lt_succ_self _),(exact_threshold _ _ _).mpr (Nat.le_refl _)⟩

end CodecDepth
