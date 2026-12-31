import Std
/- Read-only analysis of a proposed startup plan. Keys and conditions
   are opaque identifiers interned by a separate, trusted extractor.
   Higher waves start strictly after earlier waves in this model.
   Observation tickets are obligations, never generated measurements. -/
namespace Rollout

inductive Backend where
  | kubernetes | nixos | quadlet
  deriving DecidableEq, Repr

structure Key where
  backend : Backend
  realm : Nat
  kind : Nat
  name : Nat
  deriving DecidableEq, Repr

inductive Mode where
  | order | required | resource | ready | soft
  deriving DecidableEq, Repr

structure Edge where
  serial : Nat
  provider : Key
  consumer : Key
  mode : Mode
  condition : Nat
  deriving DecidableEq, Repr

structure Plan where
  generation : Nat
  catalog : List Key
  selected : List Key
  edges : List Edge
  deriving DecidableEq

structure Slot where
  key : Key
  wave : Nat
  deriving DecidableEq, Repr

def admits (p : Plan) (e : Edge) : Bool :=
  decide (e.consumer ∈ p.selected) &&
  match e.mode with
  | .required => decide (e.provider ∈ p.selected)
  | .soft => true
  | _ => decide (e.provider ∈ p.catalog)

def coherent (p : Plan) :=
  decide (p.selected ≠ [] ∧ p.selected.Nodup ∧ p.catalog.Nodup ∧
      (p.edges.map Edge.serial).Nodup) &&
  p.selected.all (fun k => decide (k ∈ p.catalog)) &&
  p.edges.all (admits p)

def strict : Mode → Bool
  | .order | .ready | .resource => true
  | _ => false

def waits : Mode → Bool
  | .ready | .resource => true
  | _ => false

def precedes (p : Plan) (a b : Key) :=
  decide (a ∈ p.selected ∧ b ∈ p.selected) &&
  p.edges.any (fun e => decide (e.provider = a ∧ e.consumer = b) && strict e.mode)

def validate (p : Plan) (s : List Slot) :=
  coherent p && (s.map Slot.key).isPerm p.selected &&
  s.all (fun a => s.all (fun b => !(precedes p a.key b.key) || decide (a.wave < b.wave)))

/- Independent descriptions use sets, quantification over slots and
   paths. The executable checker instead uses list permutation and tests. -/
structure Well (p : Plan) : Prop where
  population : p.selected ≠ []
  members : p.selected.Nodup
  identities : p.catalog.Nodup
  occurrences : (p.edges.map Edge.serial).Nodup
  included : p.selected ⊆ p.catalog
  target : ∀ e ∈ p.edges, e.consumer ∈ p.selected
  known : ∀ e ∈ p.edges, e.mode ≠ .soft → e.provider ∈ p.catalog
  closure : ∀ e ∈ p.edges, e.mode = .required → e.provider ∈ p.selected

def Before (p : Plan) (a b : Key) : Prop :=
  a ∈ p.selected ∧ b ∈ p.selected ∧
  ∃ e ∈ p.edges, e.provider = a ∧ e.consumer = b ∧
    (e.mode = .order ∨ e.mode = .ready ∨ e.mode = .resource)

structure Safe (p : Plan) (s : List Slot) : Prop where
  well : Well p
  unique : (s.map Slot.key).Nodup
  exactKeys : ∀ k, k ∈ s.map Slot.key ↔ k ∈ p.selected
  prior : ∀ i ∈ s, ∀ j ∈ s, Before p i.key j.key → i.wave < j.wave

variable {p : Plan} {s : List Slot} {a b c : Key} {n : Nat}

theorem coherent_iff (p : Plan) : coherent p = true ↔ Well p := by
  simp only [coherent,admits,Bool.and_eq_true,decide_eq_true_eq,List.all_eq_true]
  constructor
  · rintro ⟨⟨⟨a,b,c,d⟩,incl⟩,h⟩
    refine ⟨a,b,c,d,fun _ k => incl _ k,fun e he => (h e he).1,?_,?_⟩
    · intro e he nonsoft
      have g := (h e he).2
      cases m : e.mode <;> simp [m] at g nonsoft
      all_goals first | assumption | exact incl _ g
    · intro e he req
      have g := (h e he).2
      simpa [req] using g
  · intro w
    refine ⟨⟨⟨w.population,w.members,w.identities,w.occurrences⟩,fun _ h => w.included h⟩,?_⟩
    intro e he
    refine ⟨w.target e he,?_⟩
    cases m : e.mode <;> simp
    all_goals first | exact w.closure e he m | exact w.known e he (by simp [m])

theorem strict_iff (m : Mode) :
    strict m = true ↔ m = .order ∨ m = .ready ∨ m = .resource := by
  cases m <;> simp [strict]

theorem precedes_iff (p : Plan) (a b : Key) : precedes p a b = true ↔ Before p a b := by
  simp only [precedes,Before,List.any_eq_true,Bool.and_eq_true,decide_eq_true_eq,
    strict_iff,and_assoc]

theorem safe_iff (p : Plan) (s : List Slot) : validate p s = true ↔ Safe p s := by
  simp only [validate,Bool.and_eq_true,coherent_iff,List.isPerm_iff,List.all_eq_true,
    Bool.or_eq_true,Bool.not_eq_true',decide_eq_true_eq]
  constructor
  · rintro ⟨⟨w,perm⟩,ok⟩
    refine ⟨w,perm.nodup_iff.mpr w.members,fun _ => perm.mem_iff,?_⟩
    intro i hi j hj before
    exact (ok i hi j hj).resolve_left (by rw [(precedes_iff _ _ _).mpr before]; decide)
  · intro g
    refine ⟨⟨g.well,(List.perm_ext_iff_of_nodup g.unique g.well.members).mpr g.exactKeys⟩,?_⟩
    intro i hi j hj
    cases h : precedes p i.key j.key with
    | false => exact .inl rfl
    | true => exact .inr (g.prior i hi j hj ((precedes_iff _ _ _).mp h))

theorem reorder {t : List Slot} (perm : s.Perm t) (h : Safe p s) : Safe p t := by
  have k := perm.map Slot.key
  exact ⟨h.well,k.nodup_iff.mp h.unique,fun i => k.mem_iff.symm.trans (h.exactKeys i),
    fun _ hi _ hj => h.prior _ (perm.mem_iff.mpr hi) _ (perm.mem_iff.mpr hj)⟩

def emit (p : Plan) (r : Key → Nat) := p.selected.map (fun k => Slot.mk k (r k))
def Ranking (p : Plan) (r : Key → Nat) := ∀ a b, Before p a b → r a < r b

theorem emit_keys (p : Plan) (r : Key → Nat) : (emit p r).map Slot.key = p.selected := by
  simp [emit,Function.comp_def]

theorem emit_safe {r : Key → Nat} (w : Well p) (h : Ranking p r) : Safe p (emit p r) := by
  refine ⟨w,by rw [emit_keys]; exact w.members,by rw [emit_keys]; simp,?_⟩
  intro i hi j hj
  obtain ⟨a,_,rfl⟩ := List.mem_map.mp hi
  obtain ⟨b,_,rfl⟩ := List.mem_map.mp hj
  exact h a b

def wave (s : List Slot) (a : Key) :=
  ((s.find? (fun i => decide (i.key = a))).map Slot.wave).getD 0

theorem wave_exists (h : a ∈ s.map Slot.key) : Slot.mk a (wave s a) ∈ s := by
  obtain ⟨i,hi,eq⟩ := List.mem_map.mp h
  unfold wave
  cases e : s.find? (fun i => decide (i.key = a)) with
  | none =>
    have g := List.find?_eq_none.mp e i hi
    exact False.elim (g (decide_eq_true eq))
  | some j =>
    have g := List.find?_some e
    simp only [decide_eq_true_eq] at g
    have mem := List.mem_of_find?_eq_some e
    rw [← g]
    exact mem

theorem wave_emit (p : Plan) (r : Key → Nat) (a : Key) (ha : a ∈ p.selected) :
    wave (emit p r) a = r a := by
  have h := wave_exists (s := emit p r) (a := a) (by rwa [emit_keys])
  obtain ⟨x,_,e⟩ := List.mem_map.mp h
  exact (congrArg Slot.wave e).symm.trans (congrArg r (congrArg Slot.key e))

theorem ranked (h : Safe p s) : Ranking p (wave s) := by
  intro x y g
  exact h.prior _ (wave_exists ((h.exactKeys _).mpr g.1))
    _ (wave_exists ((h.exactKeys _).mpr g.2.1)) g

inductive Path (p : Plan) : Nat → Key → Key → Prop where
  | here {x} : x ∈ p.selected → Path p 0 x x
  | step {x y z k} : Before p x y → Path p k y z → Path p (k+1) x z

def Acyclic (p : Plan) : Prop := ∀ a n, ¬ Path p (n+1) a a

theorem path_start (h : Path p n a b) : a ∈ p.selected := by
  cases h with
  | here x => exact x
  | step e _ => exact e.1

theorem extend_path (h : Path p n a b) (e : Before p b c) : Path p (n+1) a c := by
  induction h with
  | here _ => exact .step e (.here e.2.1)
  | step k _ ih => exact .step k (ih e)

theorem path_progress {r : Key → Nat} (ok : Ranking p r) (h : Path p n a b) :
    r a + n ≤ r b := by
  induction h with
  | here _ => simp
  | step e _ ih =>
    have := ok _ _ e
    omega

theorem safe_acyclic (g : Safe p s) : Acyclic p := by
  intro x i h
  have := path_progress (ranked g) h
  omega

theorem cycle_refusal (h : Path p (n+1) a a) (t : List Slot) : validate p t = false := by
  apply Bool.eq_false_iff.mpr
  exact fun g => safe_acyclic ((safe_iff _ _).mp g) _ _ h

theorem path_inventory (ac : Acyclic p) (h : Path p n a b) :
    ∃ xs : List Key, xs.Nodup ∧ xs ⊆ p.selected ∧ xs.length = n+1 ∧
      ∀ k ∈ xs, ∃ d, Path p d a k := by
  induction h with
  | @here x hx =>
    refine ⟨[x],by simp,by simpa using hx,rfl,?_⟩
    intro k hk
    simp at hk
    subst k
    exact ⟨_,.here hx⟩
  | @step x y z k e _ ih =>
    obtain ⟨xs,uniq,sub,len,reach⟩ := ih
    have absent : x ∉ xs := by
      intro hx
      obtain ⟨d,r⟩ := reach x hx
      exact ac x d (.step e r)
    refine ⟨x::xs,List.nodup_cons.mpr ⟨absent,uniq⟩,?_,by simp [len],?_⟩
    · intro a ha
      rcases List.mem_cons.mp ha with rfl|u
      · exact e.1
      · exact sub u
    · intro a ha
      rcases List.mem_cons.mp ha with rfl|u
      · exact ⟨_,.here e.1⟩
      · obtain ⟨d,r⟩ := reach a u
        exact ⟨_,.step e r⟩

theorem path_bound (ac : Acyclic p) (h : Path p n a b) : n < p.selected.length := by
  obtain ⟨_,uniq,sub,len,_⟩ := path_inventory ac h
  have := uniq.length_le_of_subset sub
  omega

/- The following recurrence stores all previous wave estimates as one
   finite association list. Its fuel is a global path-length bound. -/
def peak (xs : List Nat) := xs.foldr Nat.max 0

theorem peak_upper {xs : List Nat} {n : Nat} (h : n ∈ xs) : n ≤ peak xs := by
  induction xs with
  | nil => contradiction
  | cons a xs ih =>
    rcases List.mem_cons.mp h with rfl|u
    · exact Nat.le_max_left _ _
    · exact Nat.le_trans (ih u) (Nat.le_max_right _ _)

theorem peak_attained (xs : List Nat) : peak xs = 0 ∨ peak xs ∈ xs := by
  induction xs with
  | nil => exact .inl rfl
  | cons a xs ih =>
    change max a (peak xs) = 0 ∨ max a (peak xs) ∈ (a::xs)
    by_cases h : peak xs ≤ a
    · rw [Nat.max_eq_left h]
      exact .inr (List.mem_cons.mpr (.inl rfl))
    · rw [Nat.max_eq_right (by omega)]
      exact ih.imp id (fun k => List.mem_cons.mpr (.inr k))

def predecessors (p : Plan) (b : Key) := p.selected.filter (fun a => precedes p a b)
def advance (p : Plan) (s : List Slot) (b : Key) :=
  peak ((predecessors p b).map (fun a => wave s a + 1))

def table (p : Plan) : Nat → List Slot
  | 0 => emit p (fun _ => 0)
  | d+1 => let t := table p d
           emit p (advance p t)

def height (p : Plan) (n : Nat) (k : Key) := wave (table p n) k
def earliest (p : Plan) := height p p.selected.length

theorem pred_iff : a ∈ predecessors p b ↔ Before p a b := by
  simp only [predecessors,List.mem_filter,precedes_iff]
  exact ⟨And.right, fun h => ⟨h.1,h⟩⟩

theorem height_base (h : b ∈ p.selected) : height p 0 b = 0 :=
  wave_emit p (fun _ => 0) b h

theorem height_step (h : b ∈ p.selected) (n : Nat) :
    height p (n+1) b = peak ((predecessors p b).map (fun a => height p n a + 1)) :=
  wave_emit p (advance p (table p n)) b h

theorem height_reached (hb : b ∈ p.selected) (d : Nat) :
    ∃ a, Path p (height p d b) a b := by
  induction d generalizing b with
  | zero =>
    rw [height_base hb]
    exact ⟨_,.here hb⟩
  | succ d ih =>
    rw [height_step hb d]
    rcases peak_attained ((predecessors p b).map (fun a => height p d a + 1)) with z|u
    · rw [z]
      exact ⟨_,.here hb⟩
    · obtain ⟨x,hx,e⟩ := List.mem_map.mp u
      have prior := pred_iff.mp hx
      obtain ⟨a,ha⟩ := ih prior.1
      rw [← e]
      exact ⟨a,extend_path ha prior⟩

theorem split_last {k : Nat} (h : Path p k a b) (l : k = n+1) :
    ∃ c, Path p n a c ∧ Before p c b := by
  induction h generalizing n with
  | here _ => contradiction
  | @step x y z k e tail ih =>
    have eq := Nat.succ.inj l
    subst n
    cases k with
    | zero =>
      cases tail
      exact ⟨x,.here e.1,e⟩
    | succ k =>
      obtain ⟨c,hc,g⟩ := ih rfl
      exact ⟨c,.step e hc,g⟩

theorem path_below_height (h : Path p n a b) {fuel : Nat} (bound : n ≤ fuel) :
    n ≤ height p fuel b := by
  induction fuel generalizing n b with
  | zero => exact Nat.le_trans bound (Nat.zero_le _)
  | succ k ih =>
    cases n with
    | zero => exact Nat.zero_le _
    | succ n =>
      obtain ⟨c,prefixPath,e⟩ := split_last h rfl
      have g := ih prefixPath (Nat.le_of_succ_le_succ bound)
      rw [height_step e.2.1 k]
      exact Nat.le_trans (Nat.succ_le_succ g)
        (peak_upper (List.mem_map.mpr ⟨c,pred_iff.mpr e,rfl⟩))

theorem earliest_strict (ac : Acyclic p) : Ranking p (earliest p) := by
  intro x y g
  obtain ⟨a,h⟩ := height_reached g.1 p.selected.length
  have t := extend_path h g
  exact path_below_height t (Nat.le_of_lt (path_bound ac t))

theorem earliest_minimal {r : Key → Nat} (ok : Ranking p r) (ha : a ∈ p.selected) :
    earliest p a ≤ r a := by
  obtain ⟨b,h⟩ := height_reached ha p.selected.length
  have k := path_progress ok h
  unfold earliest
  omega

theorem earliest_bound (ac : Acyclic p) (ha : a ∈ p.selected) :
    earliest p a < p.selected.length := by
  obtain ⟨b,h⟩ := height_reached ha p.selected.length
  exact path_bound ac h

theorem schedule_exists (p : Plan) :
    (∃ s, Safe p s) ↔ Well p ∧ Acyclic p := by
  constructor
  · rintro ⟨s,h⟩
    exact ⟨h.well,safe_acyclic h⟩
  · rintro ⟨w,ac⟩
    exact ⟨_,emit_safe w (earliest_strict ac)⟩

theorem rank_exists (p : Plan) : (∃ r, Ranking p r) ↔ Acyclic p := by
  constructor
  · rintro ⟨r,h⟩ x d path
    have := path_progress h path
    omega
  · exact fun ac => ⟨_,earliest_strict ac⟩

def propose (p : Plan) :=
  if coherent p then
    let s := emit p (earliest p)
    if validate p s then some s else none
  else none

theorem proposal_iff (p : Plan) (s : List Slot) : propose p = some s ↔
    Well p ∧ Acyclic p ∧ s = emit p (earliest p) := by
  simp only [propose]
  constructor
  · split
    · split
      · rename_i h
        have g := (safe_iff _ _).mp h
        exact fun e => ⟨g.well,safe_acyclic g,(Option.some.inj e).symm⟩
      · intro e; contradiction
    · intro e; contradiction
  · rintro ⟨w,ac,rfl⟩
    simp only [if_pos ((coherent_iff _).mpr w),if_pos ((safe_iff _ _).mpr
      (emit_safe w (earliest_strict ac)))]

theorem proposal_safe (h : propose p = some s) : Safe p s := by
  obtain ⟨g,ac,rfl⟩ := (proposal_iff _ _).mp h
  exact emit_safe g (earliest_strict ac)

theorem refusal_iff (p : Plan) : propose p = none ↔ ¬ ∃ s, Safe p s := by
  rw [schedule_exists]
  constructor
  · rintro h ⟨w,ac⟩
    have g := (proposal_iff p _).mpr ⟨w,ac,rfl⟩
    rw [h] at g
    contradiction
  · intro g
    cases e : propose p with
    | none => rfl
    | some s =>
      obtain ⟨w,ac,_⟩ := (proposal_iff _ _).mp e
      exact False.elim (g ⟨w,ac⟩)

theorem optimal {t : List Slot} (h : propose p = some s)
    (k : validate p t = true) (ha : a ∈ p.selected) : wave s a ≤ wave t a := by
  obtain ⟨_,_,rfl⟩ := (proposal_iff _ _).mp h
  rw [wave_emit p _ a ha]
  exact earliest_minimal (ranked ((safe_iff _ _).mp k)) ha

/- Evidence is a separate input for hypothetical review. There is no
   operational interface. A positive row is bound to the generation, exact
   occurrence and consumer wave at which the condition must hold. -/
structure Record where
  generation : Nat
  edge : Edge
  boundary : Nat
  passed : Bool
  deriving DecidableEq, Repr

def guards (p : Plan) := p.edges.filter (fun e => waits e.mode)
def expected (p : Plan) (s : List Slot) (e : Edge) : Record :=
  ⟨p.generation,e,wave s e.consumer,true⟩
def obligations (p : Plan) (s : List Slot) := (guards p).map (expected p s)
def review (p : Plan) (s : List Slot) (obs : List Record) :=
  validate p s && obs.isPerm (obligations p s)

def RequiredRow (p : Plan) (s : List Slot) (r : Record) : Prop :=
  r.edge ∈ p.edges ∧ (r.edge.mode = .resource ∨ r.edge.mode = .ready) ∧
  r.generation = p.generation ∧ r.boundary = wave s r.edge.consumer ∧ r.passed = true

structure Supported (p : Plan) (s : List Slot) (obs : List Record) : Prop where
  safe : Safe p s
  distinct : obs.Nodup
  exactRows : ∀ r, r ∈ obs ↔ RequiredRow p s r

variable {obs : List Record} {e : Edge} {r : Record}

theorem waits_iff (m : Mode) : waits m = true ↔ m = .resource ∨ m = .ready := by
  cases m <;> simp [waits]

theorem obligated (p : Plan) (s : List Slot) (r : Record) :
    r ∈ obligations p s ↔ RequiredRow p s r := by
  constructor
  · intro h
    obtain ⟨e,g,rfl⟩ := List.mem_map.mp h
    have q := List.mem_filter.mp g
    exact ⟨q.1,(waits_iff _).mp q.2,rfl,rfl,rfl⟩
  · obtain ⟨gen,edge,bound,ok⟩ := r
    rintro ⟨he,h,e,k,q⟩
    exact List.mem_map.mpr ⟨edge,List.mem_filter.mpr ⟨he,(waits_iff _).mpr h⟩,
      by simp only [expected]; congr 1 <;> exact Eq.symm (by assumption)⟩

theorem obligation_unique (w : Well p) (s : List Slot) : (obligations p s).Nodup := by
  have g := w.occurrences
  unfold List.Nodup at *
  rw [List.pairwise_map] at g
  unfold obligations guards
  rw [List.pairwise_map]
  apply (g.filter _).imp
  intro i j h e
  exact h (congrArg (fun r : Record => r.edge.serial) e)

theorem supported_iff (p : Plan) (s : List Slot) (obs : List Record) :
    review p s obs = true ↔ Supported p s obs := by
  rw [review,Bool.and_eq_true,safe_iff,List.isPerm_iff]
  constructor
  · rintro ⟨h,perm⟩
    exact ⟨h,perm.nodup_iff.mpr (obligation_unique h.well _),
      fun r => perm.mem_iff.trans (obligated p s r)⟩
  · intro h
    refine ⟨h.safe,(List.perm_ext_iff_of_nodup h.distinct (obligation_unique h.safe.well _)).mpr ?_⟩
    exact fun r => (h.exactRows r).trans (obligated p s r).symm

theorem witness_needed (h : review p s obs = true) (m : e ∈ p.edges)
    (k : e.mode = .resource ∨ e.mode = .ready) : expected p s e ∈ obs :=
  (((supported_iff _ _ _).mp h).exactRows _).mpr ⟨m,k,rfl,rfl,rfl⟩

theorem stale_refusal (m : r ∈ obs)
    (bad : r.generation ≠ p.generation ∨ r.boundary ≠ wave s r.edge.consumer ∨ r.passed = false) :
    review p s obs = false := by
  apply Bool.eq_false_iff.mpr
  intro h
  obtain ⟨_,_,a,b,c⟩ := (((supported_iff _ _ _).mp h).exactRows r).mp m
  simp [a,b,c] at bad

theorem no_duplicate (r : Record) (rs : List Record) : review p s (r::r::rs) = false := by
  apply Bool.eq_false_iff.mpr
  intro h
  have := ((supported_iff _ _ _).mp h).distinct
  simp at this

theorem provider_progress (h : validate p s = true) (m : e ∈ p.edges)
    (k : e.mode = .order ∨ e.mode = .ready ∨ e.mode = .resource)
    (selected : e.provider ∈ p.selected) :
    wave s e.provider < wave s e.consumer := by
  have g := (safe_iff _ _).mp h
  exact ranked g _ _ ⟨selected,g.well.target _ m,e,m,rfl,rfl,k⟩

theorem guard_law (h : review p s obs = true) (m : e ∈ p.edges)
    (k : e.mode = .resource ∨ e.mode = .ready) :
    e.provider ∈ p.catalog ∧ expected p s e ∈ obs ∧
      (e.provider ∈ p.selected → wave s e.provider < wave s e.consumer) := by
  have g := ((supported_iff _ _ _).mp h).safe
  exact ⟨g.well.known _ m (by rcases k with k|k <;> simp [k]),witness_needed h m k,
    provider_progress ((safe_iff _ _).mpr g) m (Or.inr k.symm)⟩

/- A mathematical relabeling preserves the entire dependency vocabulary.
   Concrete adapters must separately justify that their extraction and
   target semantics realize this map. Evidence is not transferred. -/
def renameEdge (f : Key → Key) (e : Edge) :=
  { e with provider := f e.provider,consumer := f e.consumer }
def renamePlan (f : Key → Key) (p : Plan) : Plan :=
  ⟨p.generation,p.catalog.map f,p.selected.map f,p.edges.map (renameEdge f)⟩
def renameSlots (f : Key → Key) (s : List Slot) :=
  s.map (fun x => Slot.mk (f x.key) x.wave)

theorem mapped_unique {xs : List Key} {f : Key → Key} (inj : Function.Injective f)
    (d : xs.Nodup) : (xs.map f).Nodup := by
  unfold List.Nodup at *
  rw [List.pairwise_map]
  exact d.imp (fun h e => h (inj e))

theorem renamed_well {f : Key → Key} (inj : Function.Injective f) (w : Well p) :
    Well (renamePlan f p) := by
  refine ⟨?_,mapped_unique inj w.members,mapped_unique inj w.identities,?_,?_,?_,?_,?_⟩
  · simpa [renamePlan] using w.population
  · simpa [renamePlan,List.map_map,Function.comp_def,renameEdge] using w.occurrences
  · intro k h
    obtain ⟨x,hx,rfl⟩ := List.mem_map.mp h
    exact List.mem_map.mpr ⟨x,w.included hx,rfl⟩
  · intro e he
    obtain ⟨x,hx,rfl⟩ := List.mem_map.mp he
    exact List.mem_map.mpr ⟨_,w.target x hx,rfl⟩
  · intro e he known
    obtain ⟨x,hx,rfl⟩ := List.mem_map.mp he
    exact List.mem_map.mpr ⟨_,w.known x hx known,rfl⟩
  · intro e he req
    obtain ⟨x,hx,rfl⟩ := List.mem_map.mp he
    exact List.mem_map.mpr ⟨_,w.closure x hx req,rfl⟩

theorem rename_before {f : Key → Key} (inj : Function.Injective f) :
    Before (renamePlan f p) (f a) (f b) ↔ Before p a b := by
  constructor
  · rintro ⟨x,y,e,h,r,u,k⟩
    obtain ⟨a',ha,ae⟩ := List.mem_map.mp x
    obtain ⟨b',hb,be⟩ := List.mem_map.mp y
    obtain ⟨z,hz,rfl⟩ := List.mem_map.mp h
    exact ⟨inj ae ▸ ha, inj be ▸ hb,z,hz,inj r,inj u,k⟩
  · rintro ⟨x,y,e,h,r,u,k⟩
    exact ⟨List.mem_map.mpr ⟨a,x,rfl⟩,List.mem_map.mpr ⟨b,y,rfl⟩,
      _,List.mem_map.mpr ⟨e,h,rfl⟩,congrArg f r,congrArg f u,k⟩

theorem rename_guard (f : Key → Key) (p : Plan) :
    guards (renamePlan f p) = (guards p).map (renameEdge f) := by
  simp [guards,renamePlan,List.filter_map,Function.comp_def,renameEdge]

theorem rename_safe {f : Key → Key} (inj : Function.Injective f) (h : Safe p s) :
    Safe (renamePlan f p) (renameSlots f s) := by
  have ids : (renameSlots f s).map Slot.key = (s.map Slot.key).map f := by
    simp [renameSlots,Function.comp_def]
  refine ⟨renamed_well inj h.well, by rw [ids]; exact mapped_unique inj h.unique,?_,?_⟩
  · have g := ((List.perm_ext_iff_of_nodup h.unique h.well.members).mpr h.exactKeys).map f
    rw [ids]
    exact fun _ => g.mem_iff
  · intro i hi j hj
    obtain ⟨x,hx,rfl⟩ := List.mem_map.mp hi
    obtain ⟨y,hy,rfl⟩ := List.mem_map.mp hj
    exact fun z => h.prior x hx y hy ((rename_before (a := x.key) (b := y.key) inj).mp z)

theorem renamed_rank {f : Key → Key} {r : Key → Nat} (inj : Function.Injective f)
    (h : Ranking (renamePlan f p) r) : Ranking p (fun k => r (f k)) :=
  fun a b e => h (f a) (f b) ((rename_before inj).mpr e)

theorem renamed_feasibility {f : Key → Key} (inj : Function.Injective f) (h : Well p) :
    (∃ t, Safe (renamePlan f p) t) ↔ ∃ s, Safe p s := by
  constructor
  · rintro ⟨_,g⟩
    exact ⟨_,emit_safe h (renamed_rank inj (ranked g))⟩
  · rintro ⟨_,g⟩
    exact ⟨_,rename_safe inj g⟩

theorem renamed_earliest {f : Key → Key} (inj : Function.Injective f)
    (w : Well p) (ac : Acyclic p) (ha : a ∈ p.selected) :
    earliest (renamePlan f p) (f a) = earliest p a := by
  have r := earliest_strict ac
  have g := rename_safe inj (emit_safe w r)
  apply Nat.le_antisymm
  · have hf : f a ∈ (renamePlan f p).selected := List.mem_map.mpr ⟨a,ha,rfl⟩
    have k := earliest_minimal (ranked g) hf
    have h := wave_exists ((g.exactKeys _).mpr hf)
    obtain ⟨x,hx,e⟩ := List.mem_map.mp h
    obtain ⟨y,_,rfl⟩ := List.mem_map.mp hx
    have key : y = a := inj (congrArg Slot.key e)
    subst y
    exact Nat.le_trans k (Nat.le_of_eq (congrArg Slot.wave e).symm)
  · exact earliest_minimal (renamed_rank inj (earliest_strict (safe_acyclic g))) ha

/- Synthetic controls use a qualified key for a pre-existing artifact,
   a service selected for the review and a dependent workload. They are
   mathematical plans. No deployment engine is invoked. -/
def store : Key := ⟨.quadlet,8,1,1⟩
def web : Key := ⟨.quadlet,8,1,2⟩
def mount : Key := ⟨.quadlet,8,2,1⟩
def one (m : Mode) : Edge := ⟨1,store,web,m,41⟩
def pair (m : Mode) : Plan := ⟨7,[store,web],[store,web],[one m]⟩
def external (m : Mode) : Plan := {pair m with selected := [web]}
def sameWave : List Slot := [⟨store,0⟩,⟨web,0⟩]
def sequential : List Slot := [⟨store,0⟩,⟨web,1⟩]
def solo : List Slot := [⟨web,0⟩]
def both (m : Mode) : Plan :=
  {pair m with edges := [one m,⟨2,web,store,m,42⟩]}

theorem order_not_membership :
    validate (external .order) solo = true ∧
    validate (external .required) solo = false := by decide +kernel

theorem membership_not_order :
    validate (pair .required) sameWave = true ∧
    validate (pair .order) sameWave = false := by decide +kernel

theorem order_not_readiness :
    review (pair .order) sequential [] = true ∧
    validate (pair .ready) sequential = true ∧
    review (pair .ready) sequential [] = false := by decide +kernel

theorem resource_not_ready :
    let obs := [Record.mk 7 (one .resource) 1 true]
    review (pair .resource) sequential obs = true ∧
    review (pair .ready) sequential obs = false := by decide +kernel

theorem soft_not_resource :
    review (external .soft) solo [] = true ∧
    review (external .resource) solo [] = false ∧
    review (external .resource) solo [⟨7,one .resource,0,true⟩] = true := by decide +kernel

theorem cycles_have_types :
    propose (both .order) = none ∧
    propose (both .ready) = none ∧
    propose (both .required) = some sameWave ∧
    propose (both .soft) = some sameWave := by decide +kernel

theorem impossible_pair (s : List Slot) : validate (both .order) s = false := by
  apply Bool.eq_false_iff.mpr
  intro h
  have neg := (refusal_iff _).mp cycles_have_types.1
  exact neg ⟨s,(safe_iff _ _).mp h⟩

def workload : Plan :=
  ⟨9,[store,web,mount],[store,web],
    [one .ready,⟨2,mount,store,.resource,3⟩,⟨3,store,web,.required,0⟩]⟩
def supplied : List Record :=
  [⟨9,⟨2,mount,store,.resource,3⟩,0,true⟩,⟨9,one .ready,1,true⟩]

theorem worked_plan :
    propose workload = some sequential ∧ review workload sequential supplied = true ∧
    review workload sameWave supplied = false ∧ review workload sequential [] = false := by
  decide +kernel

theorem worked_optimum (s : List Slot) (h : validate workload s = true) : 1 ≤ wave s web :=
  optimal worked_plan.1 h (show web ∈ workload.selected from by decide)

theorem drop_record (s : List Slot) :
    review workload s [⟨9,one .ready,1,true⟩] = false := by
  apply Bool.eq_false_iff.mpr
  intro h
  have k := witness_needed (e := ⟨2,mount,store,.resource,3⟩) h (by decide) (by decide)
  have := congrArg (fun r : Record => r.edge.serial) (List.mem_singleton.mp k)
  contradiction

example : review workload sequential [⟨8,one .ready,1,true⟩,⟨9,⟨2,mount,store,.resource,3⟩,0,true⟩] =
    false := by decide +kernel
example : review workload sequential [⟨9,one .ready,0,true⟩,⟨9,⟨2,mount,store,.resource,3⟩,0,true⟩] =
    false := by decide +kernel
example : review workload sequential [⟨9,one .ready,1,false⟩,⟨9,⟨2,mount,store,.resource,3⟩,0,true⟩] =
    false := by decide +kernel
example : validate (pair .order) [⟨store,0⟩,⟨store,1⟩] = false := by decide +kernel
example : propose {workload with selected := []} = none := by decide +kernel
example : propose {workload with catalog := [store,web]} = none := by decide +kernel
example : propose {workload with edges := one .order :: workload.edges} = none := by decide +kernel
example : validate workload sequential.reverse = true := by decide +kernel
example : review workload sequential.reverse supplied.reverse = true := by decide +kernel
example : propose {pair .order with edges := [⟨1,web,web,.order,0⟩]} = none := by decide +kernel
example : propose {external .soft with catalog := [web]} = some solo := by decide +kernel
example : validate {workload with selected := web::workload.selected} sequential = false :=
    by decide +kernel
example : propose {workload with catalog := store::workload.catalog} = none := by decide +kernel

end Rollout
