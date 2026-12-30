-- SPDX-License-Identifier: Apache-2.0
import Replay
import CodecCases
import DeployArguments
import Stack
import ExactBridge

/-! Model boundary for ReGen 2.2. A checked exchange must explain the actual
forward artifact. A candidate is a passive projection, never a deployment. -/
namespace Release22

open Codec

/-- The product omits the model's delimiter spaces and writes one LF.
    Emit tokens, not parsed numbers: ordered fields, text and scalar lexemes survive. -/
def compactToken : Tok → Bytes
  | .assign => [58]
  | .sep => [44]
  | t => emit .json 0 t

def compact (d : Doc) : Bytes := 123 :: (d.flatMap compactToken ++ [125,10])

/-- The selected canonical subset is deliberately smaller than all TOML values. -/
def checked (source model forward recovered : Bytes) : Bool :=
  agrees model source && agrees model recovered &&
    decide ((read .json model).map compact = some forward)

theorem checked_iff {s j f r : Bytes} : checked s j f r = true ↔
    ∃ d, valid d = true ∧ s = toml d ∧ j = json d ∧ f = compact d ∧ r = s := by
  simp only [checked, Bool.and_eq_true, decide_eq_true_eq]
  constructor
  · rintro ⟨⟨a,b⟩,out⟩
    obtain ⟨d,v,h,t⟩ := (pair_iff ..).mp a
    rw [h, show read .json (json d) = some d from read_frame .json d v, Option.map_some] at out
    exact ⟨d,v,t,h,(Option.some.inj out).symm,functional b a⟩
  · rintro ⟨d,v,rfl,rfl,rfl,rfl⟩
    have h := (pair_iff (json d) (toml d)).mpr ⟨d,v,rfl,rfl⟩
    refine ⟨⟨h,h⟩,?_⟩
    rw [show read .json (json d) = some d from read_frame .json d v, Option.map_some]

theorem forward_bound {s j f r j' f' r' : Bytes} (a : checked s j f r = true)
    (b : checked s j' f' r' = true) : f = f' ∧ r = r' := by
  obtain ⟨d,v,t,_,p,q⟩ := checked_iff.mp a
  obtain ⟨e,w,u,_,x,y⟩ := checked_iff.mp b
  have eq := toml_inj v w (t.symm.trans u)
  exact ⟨p.trans ((congrArg compact eq).trans x.symm),q.trans y.symm⟩

/-- A receiver may not replace one decision with another by changing both
    the displayed number and its comparisons consistently. -/
def thresholdPage (expression : Machine.Expr) (cut shown : Int) (bits : List Bool)
    (s j f r : Bytes) : Bool :=
  checked s j f r && decide ((read .json j).bind threshold = some shown) &&
    Machine.page (Machine.space expression) expression cut shown bits

theorem thresholdPage_iff {e cut shown bits s j f r} :
    thresholdPage e cut shown bits s j f r = true ↔
    ∃ d, valid d = true ∧ s = toml d ∧ j = json d ∧ f = compact d ∧ r = s ∧ threshold d = some shown ∧
      Machine.Meaning e shown ∧ bits = RecoveredNumbers.flags shown cut := by
  simp only [thresholdPage, Bool.and_eq_true, checked_iff, decide_eq_true_eq,
    Machine.page_iff, Nat.le_refl, true_and]
  constructor
  · rintro ⟨⟨⟨d,v,a,b,c,r⟩,field⟩,meaning,bits⟩
    rw [b, show read .json (json d) = some d from read_frame .json d v, Option.bind_some] at field
    exact ⟨d,v,a,b,c,r,field,meaning,bits⟩
  · rintro ⟨d,v,a,b,c,r,field,meaning,bits⟩
    refine ⟨⟨⟨d,v,a,b,c,r⟩,?_⟩,meaning,bits⟩
    rw [b, show read .json (json d) = some d from read_frame .json d v, Option.bind_some,field]

theorem accepts_975 : thresholdPage Machine.case975 1 1 (RecoveredNumbers.flags 1 1)
    (toml sample) (json sample) (compact sample) (toml sample) = true := by
  exact thresholdPage_iff.mpr ⟨sample,valid_sample,rfl,rfl,rfl,rfl,threshold_sample,
    (Machine.page_iff.mp Machine.corrected_page).2.1,rfl⟩

theorem cannot_repair_975 {s j f r bits} : thresholdPage Machine.case975 1 0 bits s j f r = false := by
  apply Bool.eq_false_iff.mpr
  intro h
  obtain ⟨_,_,_,_,_,_,_,meaning,_⟩ := thresholdPage_iff.mp h
  have good := (Machine.page_iff.mp Machine.corrected_page).2.1
  have bad : (0 : Int) = 1 := Machine.deterministic meaning good
  contradiction

/-- Canonical unquoted cells shared by TSV and CSV. The alphabet
    excludes both delimiters, quotes, control bytes and the UTF-8 BOM. -/
def plainCell (x : Bytes) : Bool :=
  decide (x ≠ [] ∧ x.length ≤ 1048576) &&
    x.all fun b => decide (32 ≤ b ∧ b ≤ 126 ∧ b ≠ 34 ∧ b ≠ 44)

def rectangular : List (List Bytes) → Bool
  | [] => false
  | h :: rows => decide (h ≠ [] ∧ h.length ≤ 4096 ∧ h.Nodup) &&
      (h :: rows).all fun row => decide (row.length = h.length) && row.all plainCell

def tableLine (sep : Nat) : List Bytes → Bytes
  | [] => []
  | x :: xs => x ++ (if xs.isEmpty then [10] else sep :: tableLine sep xs)

def tableWire (sep : Nat) (t : List (List Bytes)) : Bytes := t.flatMap (tableLine sep)

/-- Read from the right. LF starts a row, a delimiter starts a field,
    and each remaining byte belongs to the field on its right. -/
def tableStep (sep b : Nat) (t : List (List Bytes)) : List (List Bytes) :=
  if b = 10 then [[]] :: t else
  match t with
  | (x :: xs) :: rows =>
    if b = sep then ([] :: x :: xs) :: rows else ((b :: x) :: xs) :: rows
  | _ => []

theorem plain_cell_read {sep : Nat} (d : sep = 9 ∨ sep = 44) {x : Bytes}
    (ok : ∀ b ∈ x, 32 ≤ b ∧ b ≤ 126 ∧ b ≠ 34 ∧ b ≠ 44)
    (xs : List Bytes) (rows : List (List Bytes)) :
    x.foldr (tableStep sep) (([] :: xs) :: rows) = (x :: xs) :: rows := by
  induction x with
  | nil => rfl
  | cons b x ih =>
    have bounds := ok b (by simp)
    have nl : b ≠ 10 := by omega
    have delim : b ≠ sep := by omega
    rw [List.foldr_cons, ih (fun c m => ok c (by simp [m]))]
    simp [tableStep, nl, delim]

theorem table_line_read {sep : Nat} (d : sep = 9 ∨ sep = 44)
    {row : List Bytes} (nonempty : row ≠ []) (ok : row.all plainCell = true)
    (rows : List (List Bytes)) :
    (tableLine sep row).foldr (tableStep sep) rows = row :: rows := by
  induction row with
  | nil => contradiction
  | cons x xs ih =>
    simp only [List.all_cons, Bool.and_eq_true] at ok
    have cell := ok.1
    simp only [plainCell, Bool.and_eq_true, List.all_eq_true, decide_eq_true_eq] at cell
    rw [tableLine, List.foldr_append]
    cases xs with
    | nil =>
      change x.foldr (tableStep sep) (tableStep sep 10 rows) = _
      exact plain_cell_read d cell.2 [] rows
    | cons y ys =>
      have diff : sep ≠ 10 := by omega
      simp only [List.isEmpty_cons, Bool.false_eq_true, if_false, List.foldr_cons,
        ih (by simp) ok.2]
      simp only [tableStep, diff, if_false, if_true]
      exact plain_cell_read d cell.2 (y :: ys) rows

theorem table_readback {sep : Nat} (d : sep = 9 ∨ sep = 44)
    {t : List (List Bytes)} (ok : rectangular t = true) :
    (tableWire sep t).foldr (tableStep sep) [] = t := by
  have valid : ∀ row ∈ t, row ≠ [] ∧ row.all plainCell = true := by
    cases t with
    | nil => contradiction
    | cons h rows =>
      unfold rectangular at ok
      rw [Bool.and_eq_true, decide_eq_true_eq, List.all_eq_true] at ok
      intro row m
      have ⟨len, cells⟩ := Bool.and_eq_true _ _ |>.mp (ok.2 row m)
      have same := of_decide_eq_true len
      exact ⟨fun empty => ok.1.1 (List.length_eq_zero_iff.mp (by simpa [empty] using same.symm)), cells⟩
  clear ok
  induction t with
  | nil => rfl
  | cons row rest ih =>
    have ⟨ne, cells⟩ := valid row (by simp)
    rw [tableWire, List.flatMap_cons, List.foldr_append]
    rw [show (rest.flatMap (tableLine sep)).foldr (tableStep sep) [] = rest from
      ih (fun r m => valid r (by simp [m]))]
    exact table_line_read d ne cells rest

theorem tsv_injective {t u : List (List Bytes)} (a : rectangular t = true)
    (b : rectangular u = true) (same : tableWire 9 t = tableWire 9 u) : t = u := by
  have left := table_readback (.inl rfl) a
  rw [same, table_readback (.inl rfl) b] at left
  exact left.symm

open Deploy

/-- Combine the distinct endpoint rule with mandatory inventory obligations. -/
def preview (features : List Stack.Feature) (permit : Permit) (target : Platform) (src : Config) :=
  if platform src = target then none else Stack.review features permit target src

theorem preview_iff {fs p t s c} : preview fs p t s = some c ↔
    platform s ≠ t ∧ fs = [] ∧ p.publicData = true ∧ p.projectionOnly = true ∧
    p.needs ≠ [] ∧ (∀ k ∈ p.needs, shared k = true) ∧
    ∃ w, shape w = true ∧ s = emit (platform s) w ∧ c = emit t w := by
  by_cases same : platform s = t
  · simp [preview,same]
  · simp only [preview,if_neg same,Stack.review_iff,convert_iff,allowed_iff,and_assoc]
    exact ⟨fun h => ⟨same,h⟩,fun h => h.2⟩

theorem preview_inverse {fs p t s c} (ok : preview fs p t s = some c) :
    preview fs p (platform s) c = some s := by
  have ne := (preview_iff.mp ok).1
  obtain ⟨_,conv⟩ := Stack.review_iff.mp (by simpa only [preview,if_neg ne] using ok :
    Stack.review fs p t s = some c)
  have back : platform c ≠ platform s := by rw [(same_launch conv).1]; exact Ne.symm ne
  rw [preview,if_neg back,Stack.review_iff]
  exact ⟨(preview_iff.mp ok).2.1,round_trip conv⟩

theorem mandatory_hold (fs : List Stack.Feature) (p : Permit) (t : Platform) (s : Config)
    (populated : fs ≠ []) : preview fs p t s = none := by
  cases h : preview fs p t s with
  | none => rfl
  | some _ => exact False.elim (populated (preview_iff.mp h).2.1)

theorem typed_readback {fs p s c w} (ok : preview fs p .quadlet s = some c)
    (src : project s = some w) (framed : DeployArguments.framed w = true) :
    (DeployWire.artifact c).bind DeployArguments.parse = some w := by
  have ne := (preview_iff.mp ok).1
  rw [preview,if_neg ne,Stack.review_iff] at ok
  exact DeployArguments.directed_readback (DeployArguments.directed_iff.mpr ⟨ne,ok.2⟩) src framed

/-- A supported startup proposal is minimal among valid schedules and
    carries exactly the positive observations at its own boundaries. -/
theorem startup_supported {p : Rollout.Plan} {s : List Rollout.Slot} {rows : List Rollout.Record}
    (plan : Rollout.propose p = some s) (observed : Rollout.review p s rows = true) :
    (∀ t, Rollout.Safe p t → ∀ a ∈ p.selected, Rollout.wave s a ≤ Rollout.wave t a) ∧
    rows.Nodup ∧ (∀ r, r ∈ rows ↔ Rollout.RequiredRow p s r) := by
  have witnessed := (Rollout.supported_iff _ _ _).mp observed
  exact ⟨fun t valid _ selected => Rollout.optimal plan ((Rollout.safe_iff p t).mpr valid) selected,
    witnessed.distinct, witnessed.exactRows⟩

/-- Replaying an authentic-looking *negative* vector cannot turn it positive. -/
theorem positive_replay {p e r} (bound : Replay.recheck p e r = true) (yes : r.verdict = true) :
    Machine.Meaning p.term e.shown ∧ p.hold = false ∧
    e.installed = Assurance.goal p ∧ e.candidate = p.ledger.bytes := by
  obtain ⟨⟨_,basis⟩,actual⟩ := (Replay.valid_receipt bound).mp yes
  exact ⟨basis.math,basis.policy,actual.installed,actual.candidate⟩

end Release22
