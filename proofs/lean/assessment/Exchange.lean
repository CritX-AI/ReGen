import Std
/- Deliberately small exchange. A canonical threshold is exactly one digit, zero
   or one. The final gate works on the bound Plan and Evidence, not user-supplied
   approval booleans. Real acquisition and publication remain assumptions. -/
namespace Exchange
abbrev Bytes := List Nat
def exactSrc : Bytes := [123, 34, 114, 101, 113, 117, 105, 114, 101, 109, 101, 110, 116, 34, 58, 32, 91, 34, 76, 97, 98, 34, 44, 32, 34, 55, 34, 44, 32, 34, 82, 49, 55, 34, 93, 44, 32, 34, 116, 101, 115, 116, 34, 58, 32, 91, 34, 76, 97, 98, 34, 44, 32, 34, 55, 34, 44, 32, 34, 84, 51, 34, 93, 44, 32, 34, 115, 99, 111, 112, 101, 34, 58, 32, 34, 65, 34, 44, 32, 34, 116, 104, 114, 101, 115, 104, 111, 108, 100, 34, 58, 32, 49, 125]
def zeroSrc : Bytes := [123, 34, 114, 101, 113, 117, 105, 114, 101, 109, 101, 110, 116, 34, 58, 32, 91, 34, 76, 97, 98, 34, 44, 32, 34, 55, 34, 44, 32, 34, 82, 49, 55, 34, 93, 44, 32, 34, 116, 101, 115, 116, 34, 58, 32, 91, 34, 76, 97, 98, 34, 44, 32, 34, 55, 34, 44, 32, 34, 84, 51, 34, 93, 44, 32, 34, 115, 99, 111, 112, 101, 34, 58, 32, 34, 65, 34, 44, 32, 34, 116, 104, 114, 101, 115, 104, 111, 108, 100, 34, 58, 32, 48, 125]
def exactDst : Bytes := [34, 114, 101, 113, 117, 105, 114, 101, 109, 101, 110, 116, 34, 32, 61, 32, 91, 34, 76, 97, 98, 34, 44, 32, 34, 55, 34, 44, 32, 34, 82, 49, 55, 34, 93, 10, 34, 116, 101, 115, 116, 34, 32, 61, 32, 91, 34, 76, 97, 98, 34, 44, 32, 34, 55, 34, 44, 32, 34, 84, 51, 34, 93, 10, 34, 115, 99, 111, 112, 101, 34, 32, 61, 32, 34, 65, 34, 10, 34, 116, 104, 114, 101, 115, 104, 111, 108, 100, 34, 32, 61, 32, 49, 10]
def zeroDst : Bytes := [34, 114, 101, 113, 117, 105, 114, 101, 109, 101, 110, 116, 34, 32, 61, 32, 91, 34, 76, 97, 98, 34, 44, 32, 34, 55, 34, 44, 32, 34, 82, 49, 55, 34, 93, 10, 34, 116, 101, 115, 116, 34, 32, 61, 32, 91, 34, 76, 97, 98, 34, 44, 32, 34, 55, 34, 44, 32, 34, 84, 51, 34, 93, 10, 34, 115, 99, 111, 112, 101, 34, 32, 61, 32, 34, 65, 34, 10, 34, 116, 104, 114, 101, 115, 104, 111, 108, 100, 34, 32, 61, 32, 48, 10]
def headerJ : Bytes := [123, 34, 114, 101, 113, 117, 105, 114, 101, 109, 101, 110, 116, 34, 58, 32, 91, 34, 76, 97, 98, 34, 44, 32, 34, 55, 34, 44, 32, 34, 82, 49, 55, 34, 93, 44, 32, 34, 116, 101, 115, 116, 34, 58, 32, 91, 34, 76, 97, 98, 34, 44, 32, 34, 55, 34, 44, 32, 34, 84, 51, 34, 93, 44, 32, 34, 115, 99, 111, 112, 101, 34, 58, 32, 34, 65, 34, 44, 32, 34, 116, 104, 114, 101, 115, 104, 111, 108, 100, 34, 58, 32]
def headerT : Bytes := [34, 114, 101, 113, 117, 105, 114, 101, 109, 101, 110, 116, 34, 32, 61, 32, 91, 34, 76, 97, 98, 34, 44, 32, 34, 55, 34, 44, 32, 34, 82, 49, 55, 34, 93, 10, 34, 116, 101, 115, 116, 34, 32, 61, 32, 91, 34, 76, 97, 98, 34, 44, 32, 34, 55, 34, 44, 32, 34, 84, 51, 34, 93, 10, 34, 115, 99, 111, 112, 101, 34, 32, 61, 32, 34, 65, 34, 10, 34, 116, 104, 114, 101, 115, 104, 111, 108, 100, 34, 32, 61, 32]

def encodeSource (v : Bool) : Bytes := headerJ ++ [if v then 49 else 48,125]
def encodeTarget (v : Bool) : Bytes := headerT ++ [if v then 49 else 48,10]
def decode (enc : Bool → Bytes) (b : Bytes) : Option Bool :=
  if b = enc true then some true else if b = enc false then some false else none

theorem round_trip (enc : Bool → Bytes) (h : enc false ≠ enc true) (b : Bool) :
    decode enc (enc b) = some b := by cases b <;> simp [decode,h]
theorem emitted (enc : Bool → Bytes) (bs : Bytes) (b : Bool)
    (h : decode enc bs = some b) : enc b = bs := by
  unfold decode at h
  split at h
  · cases h; exact Eq.symm (by assumption)
  · split at h
    · cases h; exact Eq.symm (by assumption)
    · contradiction

theorem different_sources : encodeSource false ≠ encodeSource true := by decide +kernel
theorem different_targets : encodeTarget false ≠ encodeTarget true := by decide +kernel
theorem source_round_trip (b : Bool) : decode encodeSource (encodeSource b) = some b :=
  round_trip _ different_sources b
theorem target_round_trip (b : Bool) : decode encodeTarget (encodeTarget b) = some b :=
  round_trip _ different_targets b

def translate (s : Bytes) := (decode encodeSource s).map encodeTarget
def agrees (s t : Bytes) := decide (translate s = some t)
theorem pair_iff (s t : Bytes) :
    agrees s t = true ↔ ∃ v, encodeSource v = s ∧ encodeTarget v = t := by
  simp only [agrees,decide_eq_true_eq,translate,Option.map_eq_some_iff]
  constructor
  · rintro ⟨v,h,j⟩
    exact ⟨v,emitted _ _ _ h,j⟩
  · rintro ⟨v,rfl,rfl⟩
    exact ⟨v,source_round_trip _,rfl⟩

theorem source_unique {s t : Bytes} {v u : Bool}
    (h : encodeSource v = s ∧ encodeTarget v = t)
    (g : encodeSource u = s ∧ encodeTarget u = t) : v = u := by
  have eq := congrArg (decode encodeSource) (h.left.trans g.left.symm)
  simpa only [source_round_trip,Option.some.injEq] using eq

theorem pair_functional {s t u : Bytes} (a : agrees s t = true) (b : agrees s u = true) :
    t = u := by
  simp only [agrees,decide_eq_true_eq] at a b
  exact Option.some.inj (a.symm.trans b)

theorem readback {s t : Bytes} (h : agrees s t = true) :
    decode encodeSource s = decode encodeTarget t := by
  obtain ⟨v,rfl,rfl⟩ := (pair_iff s t).mp h
  rw [source_round_trip,target_round_trip]

structure Plan where
  a : Int := 9223372036854775809
  b : Int := -9223372036854775808
  value : Bool := true
  ref : Bytes := exactDst
  run : Nat := 18
  cap : Nat := 94
  held : Bool := false
  deriving DecidableEq

structure Evidence where
  source : Bytes := exactSrc
  candidate : Bytes := exactDst
  disk : Bytes := exactDst
  payload : Bytes := exactDst
  terminal : Bool := true
  edges : List (Nat × Nat) := [(3,17)]
  positive : List (Nat × Nat) := [(3,17)]
  attempt : Nat × Nat × Bytes := (7,18,exactSrc)
  events : List Nat := [0,1]
  published : Nat × Bytes := (18,exactDst)
  phases : List Nat := [0,1,2,3]
  receipt : Nat × Bytes × Bytes × Bool := (18,exactDst,exactDst,false)
  deriving DecidableEq

def threshold (p : Plan) : Int := if p.value then 1 else 0
def checks (p : Plan) (s : Evidence) : List Bool :=
  [decide (p.a+p.b = threshold p),
   decide (encodeSource p.value = s.source ∧ encodeTarget p.value = s.candidate),
   decide (s.candidate = p.ref ∧ s.disk = s.candidate),
   decide (s.terminal = true ∧ s.payload = s.disk ∧ s.disk.length ≤ p.cap),
   decide (s.edges = [(3,17)] ∧ s.positive = [(3,17)]),
   decide (s.attempt = (7,p.run,s.source) ∧ (s.events = [0,1] ∨ s.events = [1,0])),
   decide (s.published = (p.run,s.disk) ∧ s.phases = [0,1,2,3]),
   decide (s.receipt = (p.run,s.candidate,p.ref,p.held) ∧ s.candidate = p.ref ∧ p.held = false)]
def accepted (p : Plan) (s : Evidence) := (checks p s).all id

structure Established (p : Plan) (s : Evidence) : Prop where
  exactValue : p.a+p.b = threshold p
  wire : encodeSource p.value = s.source ∧ encodeTarget p.value = s.candidate
  install : s.candidate = p.ref ∧ s.disk = s.candidate
  stream : s.terminal = true ∧ s.payload = s.disk ∧ s.disk.length ≤ p.cap
  graph : s.edges = [(3,17)] ∧ s.positive = [(3,17)]
  ran : s.attempt = (7,p.run,s.source) ∧ (s.events = [0,1] ∨ s.events = [1,0])
  publication : s.published = (p.run,s.disk) ∧ s.phases = [0,1,2,3]
  decision : s.receipt = (p.run,s.candidate,p.ref,p.held) ∧ s.candidate = p.ref ∧ p.held = false

theorem gates (p : Plan) (s : Evidence) : accepted p s = true ↔ Established p s := by
  simp only [accepted,checks,List.all_cons,List.all_nil,id_eq,Bool.and_eq_true,decide_eq_true_eq,and_true]
  constructor
  · rintro ⟨a,b,c,d,e,f,g,h⟩
    exact ⟨a,b,c,d,e,f,g,h⟩
  · rintro ⟨a,b,c,d,e,f,g,h⟩
    exact ⟨a,b,c,d,e,f,g,h⟩

variable {p : Plan} {s : Evidence}
theorem installation (h : accepted p s = true) : s.disk = p.ref :=
  let g := (gates _ _).mp h
  g.install.right.trans g.install.left

theorem artifact (h : accepted p s = true) : agrees s.source s.disk = true := by
  have g := (gates _ _).mp h
  exact (pair_iff _ _).mpr ⟨p.value,g.wire.left,g.wire.right.trans g.install.right.symm⟩

theorem integrated (h : accepted p s = true) :
    p.a+p.b = threshold p ∧ decode encodeSource s.source = some p.value ∧
    decode encodeTarget s.disk = some p.value ∧ s.disk = p.ref ∧
    s.payload = p.ref ∧ s.published = (p.run,p.ref) ∧ p.held = false := by
  have g := (gates _ _).mp h
  have hs : decode encodeSource s.source = some p.value := by
    rw [← g.wire.left,source_round_trip]
  have i := installation h
  exact ⟨g.exactValue,hs,(readback (artifact h)).symm.trans hs,i,g.stream.2.1.trans i,
    g.publication.left.trans (congrArg (fun x => (p.run,x)) i),g.decision.2.2⟩

theorem stale_blocks (bad : s.disk ≠ p.ref) : accepted p s ≠ true :=
  fun h => bad (installation h)
theorem hold_blocks (bad : p.held = true) : accepted p s ≠ true := by
  intro h
  have e := ((gates _ _).mp h).decision.2.2
  simp [bad] at e
theorem premature_blocks (bad : s.terminal = false) : accepted p s ≠ true := by
  intro h
  have e := ((gates _ _).mp h).stream.1
  simp [bad] at e

def snapshot (q : Plan) (e : Evidence) := (q,e,checks q e,accepted q e)
def replay (q : Plan) (e : Evidence) (r : Plan × Evidence × List Bool × Bool) :=
  decide (snapshot q e = r)

theorem replay_complete (q : Plan) (e : Evidence) (r : Plan × Evidence × List Bool × Bool) :
    replay q e r = true ↔ q = r.1 ∧ e = r.2.1 ∧ checks q e = r.2.2.1 ∧ accepted q e = r.2.2.2 := by
  rcases r with ⟨a,b,c,d⟩
  simp [replay,snapshot]

theorem retained {q : Plan} {e : Evidence} (h : replay p s (snapshot q e) = true) :
    p = q ∧ s = e := by
  have k := (replay_complete _ _ _).mp h
  exact ⟨k.1,k.2.1⟩

theorem reviewed_sound {r : Plan × Evidence × List Bool × Bool}
    (h : replay p s r = true) (ok : r.2.2.2 = true) :
    agrees s.source s.disk = true ∧ s.disk = p.ref := by
  have k := ((replay_complete _ _ _).mp h).2.2.2.trans ok
  exact ⟨artifact k,installation k⟩

def ready (p : Plan) : Evidence :=
  {source := encodeSource p.value,candidate := p.ref,disk := p.ref,payload := p.ref,
   attempt := (7,p.run,encodeSource p.value),published := (p.run,p.ref),
   receipt := (p.run,p.ref,p.ref,p.held)}
theorem realizable (p : Plan) (val : p.a+p.b = threshold p)
    (enc : encodeTarget p.value = p.ref) (limit : p.ref.length ≤ p.cap)
    (clear : p.held = false) : ∃ s, accepted p s = true := by
  refine ⟨ready p,(gates _ _).mpr ?_⟩
  constructor <;> simp [ready,val,enc,limit,clear]

def start : Plan := {}
def original : Evidence := {}
def rounded : Plan := {value := false,ref := zeroDst}
def wrong : Evidence :=
  {source := zeroSrc,candidate := zeroDst,disk := zeroDst,
   payload := zeroDst,attempt := (7,18,zeroSrc),published := (18,zeroDst),
   receipt := (18,zeroDst,zeroDst,false)}

theorem positive : accepted start original = true := by decide +kernel
theorem preserved_error : agrees wrong.source wrong.disk = true ∧ accepted rounded wrong = false := by
  decide +kernel
theorem replay_negative : replay rounded wrong (snapshot rounded wrong) = true ∧
    accepted rounded wrong = false := by decide +kernel

def cases : List (Plan × Evidence) := [
  (start,original),(rounded,wrong),
  (start,{original with candidate := zeroDst,disk := zeroDst}),
  (start,{original with disk := zeroDst}),
  (start,{original with terminal := false}),
  (start,{original with edges := [(3,3)]}),
  (start,{original with positive := [(3,17),(3,17)]}),
  (start,{original with attempt := (6,18,exactSrc)}),
  (start,{original with events := [0,2]}),
  (start,{original with phases := [0,1]}),
  ({start with held := true},{original with receipt := (18,exactDst,exactDst,true)}),
  (start,{original with receipt := (18,zeroDst,exactDst,false)}),
  (start,{original with events := [1,0]}),
  ({start with cap := 93},original),
  (start,{original with attempt := (7,17,exactSrc)}),
  (start,{original with published := (18,zeroDst)}),
  (start,{original with source := zeroSrc,attempt := (7,18,zeroSrc)}),
  (start,{original with disk := zeroDst,payload := zeroDst,published := (18,zeroDst)})]
-- All checks satisfied
example : (cases[0]?).map (fun c => checks c.1 c.2) = some [true, true, true, true, true, true, true, true] := by decide +kernel
-- Rounded threshold
example : (cases[1]?).map (fun c => checks c.1 c.2) = some [false, true, true, true, true, true, true, true] := by decide +kernel
-- Different candidate
example : (cases[2]?).map (fun c => checks c.1 c.2) = some [true, false, false, false, true, true, false, false] := by decide +kernel
-- Stale installation
example : (cases[3]?).map (fun c => checks c.1 c.2) = some [true, true, false, false, true, true, false, true] := by decide +kernel
-- Terminal missing
example : (cases[4]?).map (fun c => checks c.1 c.2) = some [true, true, true, false, true, true, true, true] := by decide +kernel
-- Wrong target role
example : (cases[5]?).map (fun c => checks c.1 c.2) = some [true, true, true, true, false, true, true, true] := by decide +kernel
-- Repeated positive row
example : (cases[6]?).map (fun c => checks c.1 c.2) = some [true, true, true, true, false, true, true, true] := by decide +kernel
-- Different revision
example : (cases[7]?).map (fun c => checks c.1 c.2) = some [true, true, true, true, true, false, true, true] := by decide +kernel
-- Absent outcome
example : (cases[8]?).map (fun c => checks c.1 c.2) = some [true, true, true, true, true, false, true, true] := by decide +kernel
-- Visible before reply
example : (cases[9]?).map (fun c => checks c.1 c.2) = some [true, true, true, true, true, true, false, true] := by decide +kernel
-- Policy hold
example : (cases[10]?).map (fun c => checks c.1 c.2) = some [true, true, true, true, true, true, true, false] := by decide +kernel
-- Stale decision
example : (cases[11]?).map (fun c => checks c.1 c.2) = some [true, true, true, true, true, true, true, false] := by decide +kernel
-- Order reversed
example : (cases[12]?).map (fun c => checks c.1 c.2) = some [true, true, true, true, true, true, true, true] := by decide +kernel
-- One byte over budget
example : (cases[13]?).map (fun c => checks c.1 c.2) = some [true, true, true, false, true, true, true, true] := by decide +kernel
-- Wrong invocation
example : (cases[14]?).map (fun c => checks c.1 c.2) = some [true, true, true, true, true, false, true, true] := by decide +kernel
-- Stale generation
example : (cases[15]?).map (fun c => checks c.1 c.2) = some [true, true, true, true, true, true, false, true] := by decide +kernel
-- Incorrect source
example : (cases[16]?).map (fun c => checks c.1 c.2) = some [true, false, true, true, true, true, true, true] := by decide +kernel
-- Substituted readback
example : (cases[17]?).map (fun c => checks c.1 c.2) = some [true, true, false, true, true, true, true, true] := by decide +kernel
end Exchange
