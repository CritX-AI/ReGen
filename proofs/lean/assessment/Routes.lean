import Contracts
import Codec
/- Concrete interpretation of the abstract relative-observation calculus.
   Every intermediate is parsed again. Cost is a declared peak of per-hop
   byte obligations and is independent of the actual release's memory usage. -/
namespace Routes
open Codec

def view (f : Format) : Contracts.View (Doc → Nat) (Option Nat) :=
  ⟨Bytes, fun bs q => (Codec.read f bs).map q⟩

def hop (i o : Format) (cap evidence : Nat) (s : Bytes) : Option Bytes :=
  (transcode i o s).bind fun t => if s.length + t.length + evidence ≤ cap then some t else none

theorem hop_iff {i o cap evidence s t} :
    hop i o cap evidence s = some t ↔
    transcode i o s = some t ∧ s.length + t.length + evidence ≤ cap := by
  simp only [hop,Option.bind_eq_some_iff]
  constructor
  · rintro ⟨b,h,g⟩
    split at g
    · cases g; exact ⟨h,by assumption⟩
    · contradiction
  · rintro ⟨h,m⟩
    exact ⟨t,h,by rw [if_pos m]⟩

theorem read_after {i o cap fee s t} (ok : hop i o cap fee s = some t) :
    Codec.read i s = Codec.read o t ∧ Codec.read i s ≠ none := by
  have g := (hop_iff.mp ok).1
  obtain ⟨d,h,rfl,rfl⟩ := (transcode_iff _ _ _ _).mp g
  simp only [read_frame _ _ h,ne_eq,reduceCtorEq,not_false_eq_true,and_self]

def step (i o : Format) (cap fee : Nat) : Contracts.Step (view i) (view o) where
  run := hop i o cap fee
  scope := fun _ => True
  sound := by
    intro s t ok q _
    exact congrArg (Option.map q) (read_after ok).1

def last : Format → List Format → Format
  | i,[] => i
  | _,o::r => last o r

def plan (cap fee : Nat) : (i : Format) → (r : List Format) →
    Contracts.Route (view i) (view (last i r))
  | i,[] => .next (step i i cap fee) .done
  | i,o::r => .next (step i o cap fee) (plan cap fee o r)

def execute (cap fee : Nat) (i : Format) (r : List Format) (s : Bytes) : Option Bytes :=
  Contracts.run (plan cap fee i r) s

def cost (fee : Nat) (d : Doc) : Format → List Format → Nat
  | i,[] => (frame i d).length + (frame i d).length + fee
  | i,o::r => max ((frame i d).length + (frame o d).length + fee) (cost fee d o r)

theorem support_all (cap fee i r q) : Contracts.support (plan cap fee i r) q := by
  induction r generalizing i with
  | nil => exact ⟨trivial,trivial⟩
  | cons o r ih => exact ⟨trivial,ih _⟩

theorem nil_eq (cap fee i s) : execute cap fee i [] s = hop i i cap fee s := by
  change (hop i i cap fee s).bind some = _
  cases hop i i cap fee s <;> rfl

theorem cons_eq (cap fee i o r s) : execute cap fee i (o::r) s =
    (hop i o cap fee s).bind (execute cap fee o r) := rfl

theorem canonical_hop {i o cap fee d t} (ok : valid d = true) :
    hop i o cap fee (frame i d) = some t ↔
    t = frame o d ∧ (frame i d).length + (frame o d).length + fee ≤ cap := by
  rw [hop_iff]
  simp only [transcode,read_frame _ _ ok,Option.map_some,Option.some.injEq]
  constructor
  · rintro ⟨rfl,h⟩; exact ⟨rfl,h⟩
  · rintro ⟨rfl,h⟩; exact ⟨rfl,h⟩

theorem canonical {d cap fee i r t} (ok : valid d = true) :
    execute cap fee i r (frame i d) = some t ↔
      t = frame (last i r) d ∧ cost fee d i r ≤ cap := by
  induction r generalizing i with
  | nil => rw [nil_eq]; exact canonical_hop ok
  | cons o r ih =>
    rw [cons_eq,Option.bind_eq_some_iff,cost,last,Nat.max_le]
    constructor
    · rintro ⟨v,h,e⟩
      obtain ⟨rfl,fits⟩ := (canonical_hop ok).mp h
      obtain ⟨eq,le⟩ := ih.mp e
      exact ⟨eq,fits,le⟩
    · rintro ⟨eq,h,le⟩
      exact ⟨_,(canonical_hop ok).mpr ⟨rfl,h⟩,ih.mpr ⟨eq,le⟩⟩

theorem origin {cap fee i r s t} (h : execute cap fee i r s = some t) :
    ∃ d, valid d = true ∧ s = frame i d := by
  cases r with
  | nil =>
    rw [nil_eq] at h
    obtain ⟨d,hv,hb,_⟩ := (transcode_iff ..).mp (hop_iff.mp h).1
    exact ⟨d,hv,hb⟩
  | cons o r =>
    rw [cons_eq,Option.bind_eq_some_iff] at h
    obtain ⟨v,hv,_⟩ := h
    obtain ⟨d,a,b,_⟩ := (transcode_iff ..).mp (hop_iff.mp hv).1
    exact ⟨d,a,b⟩

theorem run_iff {cap fee i r s t} :
    execute cap fee i r s = some t ↔ ∃ d, valid d = true ∧ s = frame i d ∧
        t = frame (last i r) d ∧ cost fee d i r ≤ cap := by
  constructor
  · intro h
    obtain ⟨d,v,rfl⟩ := origin h
    exact ⟨d,v,rfl,(canonical v).mp h⟩
  · rintro ⟨d,v,rfl,h⟩
    exact (canonical v).mpr h

theorem refused_iff {cap fee i r s} :
    execute cap fee i r s = none ↔ Codec.read i s = none ∨
      ∃ d, Codec.read i s = some d ∧ cap < cost fee d i r := by
  cases h : Codec.read i s with
  | none =>
    simp only [true_or,iff_true]
    cases q : execute cap fee i r s with
    | none => rfl
    | some t =>
      obtain ⟨d,v,e⟩ := origin q
      rw [e,read_frame _ _ v] at h
      contradiction
  | some d =>
    obtain ⟨v,e⟩ := (read_iff ..).mp h
    subst s
    simp only [reduceCtorEq,false_or,Option.some.injEq]
    constructor
    · intro no
      by_cases good : cost fee d i r ≤ cap
      · rw [(canonical v).mpr ⟨rfl,good⟩] at no; contradiction
      · exact ⟨d,rfl,by omega⟩
    · rintro ⟨u,rfl,big⟩
      cases w : execute cap fee i r (frame i d) with
      | none => rfl
      | some t =>
        have := ((canonical v).mp w).2
        omega

theorem monotone {cap fee i r s t cap'} (h : execute cap fee i r s = some t)
    (le : cap ≤ cap') : execute cap' fee i r s = some t := by
  obtain ⟨d,v,a,b,c⟩ := run_iff.mp h
  exact run_iff.mpr ⟨d,v,a,b,Nat.le_trans c le⟩

theorem noninterference {c k f g i p q s t u}
    (a : execute c f i p s = some t) (b : execute k g i q s = some u)
    (same : last i p = last i q) : t = u := by
  obtain ⟨d,h,rfl,rfl,_⟩ := run_iff.mp a
  rw [same,((canonical h).mp b).1]

theorem observations {c f i p s t} (a : execute c f i p s = some t)
    (q : Doc → Nat) : (Codec.read i s).map q = (Codec.read (last i p) t).map q :=
  Contracts.path_sound (plan c f i p) s t a q (support_all ..)

theorem fee_shift (fee n : Nat) (d : Doc) (i : Format) (r : List Format) :
    cost (fee+n) d i r = cost fee d i r + n := by
  induction r generalizing i with
  | nil => simp [cost,Nat.add_assoc]
  | cons o r ih => rw [cost,cost,ih]; omega

theorem exact_threshold {d i r fee} (v : valid d = true) :
    execute (cost fee d i r) fee i r (frame i d) = some (frame (last i r) d) ∧
    execute (cost fee d i r) (fee+1) i r (frame i d) = none := by
  refine ⟨(canonical v).mpr ⟨rfl,Nat.le_refl _⟩,refused_iff.mpr (.inr ⟨d,read_frame _ _ v,?_⟩)⟩
  rw [fee_shift]; omega

example : execute 188 0 .json [.toml] (json sample) = some (toml sample) :=
  (canonical valid_sample).mpr ⟨rfl,by decide +kernel⟩
end Routes
