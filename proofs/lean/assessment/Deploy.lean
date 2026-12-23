import Contracts
/- Read-only review of the public launch projection. Constructors are typed
   observations after platform-specific parsing. Validation of the text,
   digest spelling, sensitive-data classification and option selection remains
   at the adapter boundary. No term in this module executes a deployment. -/
namespace Deploy
inductive Platform where
  | pod | nixos | quadlet
  deriving DecidableEq, Repr
structure Launch where
  logical : String
  image : String
  argv : List String
  env : List (String × String)
  deriving DecidableEq, Repr

/- Keep the source constructors distinct. For NixOS, 'name' is the map key.
   The Quadlet ID comes from a label. 'exec' is the parsed argument vector. -/
inductive Config where
  | pod (name image : String) (args : List String) (env : List (String × String))
    (containers : Nat) (restart : String)
  | nixos (key backend image : String) (cmd : List String) (env : List (String × String))
    (autoStart : Bool) (entrypoint : Option String)
  | quadlet (image label : String) (env : List (String × String)) (exec : List String)
    (overridesEntry install : Bool)
  | unknown (platform : Platform)
  deriving DecidableEq, Repr

def platform : Config → Platform
  | .pod .. => .pod
  | .nixos .. => .nixos
  | .quadlet .. => .quadlet
  | .unknown k => k

def shape (x : Launch) :=
  decide (x.logical ≠ "" ∧ x.image ≠ "" ∧ x.argv ≠ [] ∧ x.argv.length ≤ 16 ∧
          x.env.length ≤ 16 ∧ (x.env.map Prod.fst).Nodup)

def emit : Platform → Launch → Config
  | .pod,x => .pod x.logical x.image x.argv x.env 1 "Never"
  | .nixos,x => .nixos x.logical "podman" x.image x.argv x.env false none
  | .quadlet,x => .quadlet x.image x.logical x.env x.argv false false

def unpack : Config → Option Launch
  | .pod n i a e count restart =>
      if count = 1 ∧ restart = "Never" then some ⟨n,i,a,e⟩ else none
  | .nixos n backend i a e auto entry =>
      if backend = "podman" ∧ auto = false ∧ entry = none then some ⟨n,i,a,e⟩ else none
  | .quadlet i n e a overrideEntry install =>
      if overrideEntry = false ∧ install = false then some ⟨n,i,a,e⟩ else none
  | .unknown _ => none

def project (s : Config) := (unpack s).filter shape

theorem platform_emit (t : Platform) (x : Launch) : platform (emit t x) = t := by
  cases t <;> rfl
theorem unpack_emit (t : Platform) (x : Launch) : unpack (emit t x) = some x := by
  cases t <;> simp [emit,unpack]
theorem reconstruct {s x} (ok : unpack s = some x) : s = emit (platform s) x := by
  cases s with
  | unknown => contradiction
  | _ =>
    rw [unpack] at ok
    split at ok
    · rename_i h
      cases ok
      simp only [platform,emit]
      simp_all
    · contradiction

theorem project_iff {s x} : project s = some x ↔ shape x = true ∧ s = emit (platform s) x := by
  constructor
  · intro h
    obtain ⟨ok,hx⟩ := Option.filter_eq_some_iff.mp h
    exact ⟨hx,reconstruct ok⟩
  · rintro ⟨h,e⟩
    exact Option.filter_eq_some_iff.mpr ⟨by rw [e,unpack_emit],h⟩

theorem inverse {x} (ok : shape x = true) (t : Platform) : project (emit t x) = some x :=
  Option.filter_eq_some_iff.mpr ⟨unpack_emit ..,ok⟩

inductive Need where
  | logical | image | argv | env | replicas | launchPolicy | readiness
  | service | storage | credentials | isolation | placement | rollout | host
  deriving DecidableEq, Repr

def shared : Need → Bool
  | .logical | .image | .argv | .env => true
  | _ => false
def residual (required : List Need) := required.filter (fun k => !shared k)

theorem loss_iff (d : Need) (r : List Need) :
    d ∈ residual r ↔ d ∈ r ∧ shared d = false := by simp [residual]
theorem no_loss (r : List Need) :
    residual r = [] ↔ ∀ d ∈ r, shared d = true := by
  simp [residual,List.filter_eq_nil_iff]

structure Permit where
  publicData : Bool
  projectionOnly : Bool
  needs : List Need
  deriving DecidableEq
def allowed (a : Permit) :=
  a.publicData && a.projectionOnly && decide (a.needs ≠ [] ∧ residual a.needs = [])

def convert (a : Permit) (t : Platform) (s : Config) : Option Config :=
  if allowed a then (project s).map (emit t) else none

variable {a : Permit} {s u v : Config} {i j : Platform} {x : Launch}

theorem allowed_iff :
    allowed a = true ↔ a.publicData = true ∧ a.projectionOnly = true ∧ a.needs ≠ [] ∧
       ∀ k ∈ a.needs, shared k = true := by
  simp [allowed,no_loss,and_assoc]

theorem convert_iff : convert a i s = some u ↔ allowed a = true ∧
    ∃ x, shape x = true ∧ s = emit (platform s) x ∧ u = emit i x := by
  unfold convert
  split
  · rename_i h
    simp only [Option.map_eq_some_iff,project_iff,h,true_and]
    exact ⟨fun ⟨x,⟨a,b⟩,e⟩ => ⟨x,a,b,e.symm⟩,fun ⟨x,a,b,e⟩ => ⟨x,⟨a,b⟩,e.symm⟩⟩
  · rename_i h
    simp [h]

theorem same_launch (h : convert a i s = some u) :
    platform u = i ∧ project s = project u ∧ project u ≠ none := by
  obtain ⟨_,x,hx,e,rfl⟩ := convert_iff.mp h
  rw [e,inverse hx,inverse hx,platform_emit]
  exact ⟨rfl,rfl,by simp⟩

theorem progress (permit : allowed a = true) (ok : project s = some x) (t : Platform) :
    convert a t s = some (emit t x) := by simp [convert,permit,ok]

theorem round_trip (h : convert a i s = some u) :
    convert a (platform s) u = some s := by
  obtain ⟨ok,x,b,e,rfl⟩ := convert_iff.mp h
  exact (progress ok (inverse b i) (platform s)).trans (congrArg some e.symm)

theorem diamond (h : convert a i s = some u) (j : Platform) : convert a j u = convert a j s := by
  simp only [convert,(same_launch h).2.1]

def travel (a : Permit) : List Platform → Config → Option Config
  | [],s => some s
  | t::ts,s => (convert a t s).bind (travel a ts)

theorem chain (h : travel a ts s = some u) (t : Platform) :
    convert a t u = convert a t s := by
  induction ts generalizing s with
  | nil => cases h; rfl
  | cons i ts ih =>
    rw [travel,Option.bind_eq_some_iff] at h
    obtain ⟨v,q,r⟩ := h
    exact (ih r).trans (diamond q t)

theorem no_implicit {d : Need} (req : d ∈ a.needs) (lost : shared d = false)
    (t : Platform) (s : Config) : convert a t s = none := by
  have bad : allowed a ≠ true := fun h =>
    Bool.false_ne_true (lost.symm.trans ((allowed_iff.mp h).2.2.2 d req))
  simp [convert,bad]

theorem no_route {d : Need} (req : d ∈ a.needs) (lost : shared d = false)
    (t : Platform) (ts : List Platform) (s : Config) : travel a (t::ts) s = none := by
  rw [travel,no_implicit req lost];rfl

theorem no_empty (h : a.needs = []) (t : Platform) (s : Config) : convert a t s = none := by
  simp [convert,allowed,h]

theorem fail_unknown (a : Permit) (i j : Platform) : convert a j (.unknown i) = none := by
  simp [convert,project,unpack]

theorem label_insufficient (x : Launch) (ok : shape x = true) :
    ¬ Contracts.Determines project platform := by
  intro h
  have bad := h (emit .pod x) (emit .quadlet x) ((inverse ok _).trans (inverse ok _).symm)
  rw [platform_emit,platform_emit] at bad
  contradiction

def only : Permit := ⟨true,true,[.logical,.image,.argv,.env]⟩
theorem permitted : allowed only = true := by decide
theorem needs_preserved (h : convert a i s = some u) {k} (m : k ∈ a.needs) :
    shared k = true := (allowed_iff.mp (convert_iff.mp h).1).2.2.2 k m

theorem conservative (a : Permit) (s : Config) (i : Platform) (more : List Need)
    (h : convert {a with needs := a.needs ++ more} i s = some u) (nonempty : a.needs ≠ []) :
    convert a i s = some u := by
  obtain ⟨ok,x,v,b,t⟩ := convert_iff.mp h
  obtain ⟨c,p,_,k⟩ := allowed_iff.mp ok
  exact convert_iff.mpr ⟨allowed_iff.mpr ⟨c,p,nonempty,fun d m => k d (List.mem_append_left _ m)⟩,x,v,b,t⟩

example : residual [.image,.replicas,.env,.replicas,.host] = [.replicas,.replicas,.host] := rfl
example : allowed {only with publicData := false} = false := by decide
example : allowed {only with projectionOnly := false} = false := by decide
example : unpack (.pod "a" "i" ["x"] [] 2 "Never") = none := by decide
example : unpack (.quadlet "i" "k" [] ["a"] true false) = none := by decide
example : unpack (.nixos "a" "podman" "i" ["x"] [] true none) = none := by decide
theorem shape_iff_characterized (x : Launch) :
    shape x = true ↔ x.logical ≠ "" ∧ x.image ≠ "" ∧
      0 < x.argv.length ∧ x.argv.length < 17 ∧ x.env.length < 17 ∧
      x.env.Pairwise (fun a b => a.1 ≠ b.1) := by
  simp only [shape,decide_eq_true_eq,List.Nodup,List.pairwise_map,List.length_pos_iff]
  have aa : x.argv.length ≤ 16 ↔ x.argv.length < 17 := by omega
  have bb : x.env.length ≤ 16 ↔ x.env.length < 17 := by omega
  rw [aa,bb]

end Deploy
