import Events

/- A coverage policy on directed, occurrence-identified verification obligations.
   Authority and provenance are typed input. No authentication is inferred from
   equality of the supplied records. -/
namespace Trace

structure Scope where
  issuer : Nat
  revision : Nat
  domain : Nat
  deriving DecidableEq, Repr

structure Edge where
  serial : Nat
  test : Events.Key
  target : Nat
  deriving DecidableEq, Repr

structure Plan where
  scope : Scope
  run : Nat
  source : List Nat
  approved : List Nat
  items : List Events.Item
  edges : List Edge

structure Observation where
  scope : Scope
  run : Nat
  source : List Nat
  edge : Edge
  deriving DecidableEq, Repr

inductive Row where
  | recorded (r : Observation)
  | inferred (r : Observation)
  deriving DecidableEq, Repr

structure Evidence where
  rows : List Row
  events : List Events.Event

def bind (p : Plan) (x : Edge) : Observation := ⟨p.scope,p.run,p.source,x⟩

def takeRecord : Row → Option Observation
  | .recorded r => some r
  | .inferred _ => none

def observed (rs : List Row) := rs.filterMap takeRecord

/- The independently supplied approved population must be covered in full.
   A test may check multiple requirements. Repeated endpoint pairs require
   different occurrence serials. An extra raw observation is a discrepancy. -/
structure Valid (p : Plan) : Prop where
  source : p.source ≠ []
  population : p.approved ≠ []
  distinct : p.approved.Nodup
  forest : Events.forest p.items = true
  current : ∀ i ∈ p.items, i.key.run = p.run
  serials : (p.edges.map Edge.serial).Nodup
  typed : ∀ x ∈ p.edges, x.test ∈ p.items.map Events.Item.key ∧ x.target ∈ p.approved
  total : ∀ r ∈ p.approved, ∃ x ∈ p.edges, x.target = r

def planCheck (p : Plan) : Bool :=
  decide (p.source ≠ []) && decide (p.approved ≠ []) && decide p.approved.Nodup &&
  Events.forest p.items && p.items.all (fun i => i.key.run == p.run) &&
  decide (p.edges.map Edge.serial).Nodup &&
  p.edges.all (fun x => decide (x.test ∈ p.items.map Events.Item.key ∧ x.target ∈ p.approved)) &&
  p.approved.all (fun r => p.edges.any (fun x => x.target == r))

def accept (p : Plan) (e : Evidence) : Bool :=
  planCheck p && (observed e.rows).isPerm (p.edges.map (bind p)) && Events.credit p.items e.events

def canonical (p : Plan) : Evidence :=
  ⟨(p.edges.map (bind p)).map Row.recorded, Events.run p.items .pass⟩

variable {p q : Plan} {e f : Evidence}

theorem planCheck_iff : planCheck p = true ↔ Valid p := by
  simp only [planCheck, Bool.and_eq_true_iff, decide_eq_true_eq,
    List.all_eq_true, List.any_eq_true, beq_iff_eq, and_assoc]
  constructor
  · rintro ⟨a,b,c,d,e',f',g,h⟩
    exact ⟨a,b,c,d,e',f',g,h⟩
  · intro h
    exact ⟨h.source,h.population,h.distinct,h.forest,h.current,h.serials,h.typed,h.total⟩

theorem execution (h : accept p e = true) : Events.credit p.items e.events = true :=
  (Bool.and_eq_true_iff.mp h).2

theorem accept_iff : accept p e = true ↔
    Valid p ∧ (observed e.rows).Perm (p.edges.map (bind p)) ∧
    e.events.Perm (Events.run p.items .pass) := by
  rw [accept,Bool.and_eq_true_iff,Bool.and_eq_true_iff,planCheck_iff,List.isPerm_iff,
      Events.exact_reconstruction]
  exact ⟨fun ⟨⟨a,b⟩,_,d⟩ => ⟨a,b,d⟩,fun ⟨a,b,c⟩ => ⟨⟨a,b⟩,a.forest,c⟩⟩

theorem canonical_rows (p : Plan) : observed (canonical p).rows = p.edges.map (bind p) := by
  simp [canonical,observed,List.filterMap_map,Function.comp_def,takeRecord]

theorem realizable (h : Valid p) : accept p (canonical p) = true :=
  accept_iff.mpr ⟨h,by rw [canonical_rows], List.Perm.refl _⟩

theorem exists_iff : (∃ e, accept p e = true) ↔ Valid p :=
  ⟨fun ⟨_,h⟩ => (accept_iff.mp h).1,fun hp => ⟨canonical p,realizable hp⟩⟩

theorem row_origin (h : accept p e = true) {r : Observation} (hr : r ∈ observed e.rows) :
    ∃ x ∈ p.edges, bind p x = r :=
  List.mem_map.mp ((accept_iff.mp h).2.1.subset hr)

theorem bound_source (h : accept p e = true) {r : Observation} (hr : r ∈ observed e.rows) :
    r.source = p.source := by
  obtain ⟨x,_,rfl⟩ := row_origin h hr
  rfl

theorem context (h : accept p e = true) {r : Observation} (hr : r ∈ observed e.rows) :
    r.scope = p.scope ∧ r.run = p.run ∧ r.source = p.source ∧ r.edge ∈ p.edges := by
  obtain ⟨x,hx,rfl⟩ := row_origin h hr
  exact ⟨rfl,rfl,rfl,hx⟩

theorem member_iff {r : Observation} {rs : List Row} :
    r ∈ observed rs ↔ Row.recorded r ∈ rs := by
  constructor
  · intro hr
    obtain ⟨a,ha,eq⟩ := List.mem_filterMap.mp hr
    cases a with
    | recorded x => exact (Option.some.inj eq : x = r) ▸ ha
    | inferred => contradiction
  · exact fun hr => List.mem_filterMap.mpr ⟨_, hr, rfl⟩

theorem approved_iff (hp : Valid p) (r : Nat) :
    r ∈ p.approved ↔ ∃ x ∈ p.edges, x.target = r := by
  constructor
  · exact hp.total r
  · rintro ⟨x,hx,rfl⟩
    exact (hp.typed x hx).2

theorem has_edge (hp : Valid p) : ∃ x, x ∈ p.edges := by
  obtain ⟨a,ha⟩ := List.exists_mem_of_ne_nil _ hp.population
  obtain ⟨x,hx,_⟩ := hp.total a ha
  exact ⟨x,hx⟩

theorem has_observation (h : accept p e = true) : ∃ r, r ∈ observed e.rows := by
  obtain ⟨x,hx⟩ := has_edge (accept_iff.mp h).1
  exact ⟨bind p x,(accept_iff.mp h).2.1.symm.subset (List.mem_map.mpr ⟨x,hx,rfl⟩)⟩

theorem nonspeculative (h : accept p e = true) {x : Edge} (hx : x ∈ p.edges) :
    Row.recorded (bind p x) ∈ e.rows :=
  member_iff.mp ((accept_iff.mp h).2.1.symm.subset (List.mem_map.mpr ⟨x,hx,rfl⟩))

theorem endpoint_credit (h : accept p e = true) {r : Observation} (hr : r ∈ observed e.rows) :
    r.edge.target ∈ p.approved ∧ r.edge.test.run = p.run ∧
    ∃ i ∈ p.items, i.key = r.edge.test ∧
      Events.Event.start i.key i.parent ∈ e.events ∧
      Events.Event.finish i.key .pass ∈ e.events := by
  have hp := (accept_iff.mp h).1
  obtain ⟨hk,ht⟩ := hp.typed _ (context h hr).2.2.2
  obtain ⟨i,hi,eq⟩ := List.mem_map.mp hk
  exact ⟨ht,eq ▸ hp.current i hi,i,hi,eq,Events.positive_member (execution h) hi⟩

theorem lookup_directed (h : accept p e = true) :
    ((observed e.rows).map Observation.edge).Perm p.edges := by
  have k := (accept_iff.mp h).2.1.map Observation.edge
  simpa [List.map_map,Function.comp_def,bind] using k

theorem mapped_count (h : accept p e = true) {A : Type} [BEq A] (g : Edge → A) (a : A) :
    ((observed e.rows).map (fun r => g r.edge)).count a = (p.edges.map g).count a := by
  simpa [Function.comp_def] using ((lookup_directed h).map g).count_eq a

theorem parallel_count (h : accept p e = true) (k : Events.Key) (r : Nat) :
    ((observed e.rows).map (fun o => (o.edge.test,o.edge.target))).count (k,r) =
    (p.edges.map (fun x => (x.test,x.target))).count (k,r) :=
  mapped_count h (fun x => (x.test,x.target)) (k,r)

theorem serial_once (h : accept p e = true) {x : Edge} (hx : x ∈ p.edges) :
    ((observed e.rows).map (fun o => o.edge.serial)).count x.serial = 1 := by
  rw [mapped_count h Edge.serial, (accept_iff.mp h).1.serials.count,
      if_pos (List.mem_map.mpr ⟨x,hx,rfl⟩)]

theorem coverage (h : accept p e = true) {a : Nat} (ha : a ∈ p.approved) :
    ∃ x ∈ p.edges, x.target = a ∧ Row.recorded (bind p x) ∈ e.rows ∧
      ((observed e.rows).map (fun o => o.edge.serial)).count x.serial = 1 ∧
      Events.Event.finish x.test .pass ∈ e.events ∧
      (e.events.map Events.project).count (.finish x.test) = 1 := by
  have hp := (accept_iff.mp h).1
  obtain ⟨x,hx,eq⟩ := hp.total _ ha
  obtain ⟨i,hi,hk⟩ := List.mem_map.mp (hp.typed x hx).1
  have hc := execution h
  refine ⟨x,hx,eq,nonspeculative h hx,serial_once h hx,?_⟩
  rw [← hk]
  exact ⟨(Events.positive_member hc hi).2,
         (Events.paired_once (Events.credit_iff.mp hc).1 hi).2⟩

def singleton (run : Nat) (source : List Nat) : Plan :=
  let k : Events.Key := ⟨run,0,3,0⟩
  ⟨⟨1,7,1⟩, run, source, [17], [⟨k,none,0⟩], [⟨1,k,17⟩]⟩

theorem singleton_valid (run : Nat) (source : List Nat) (h : source ≠ []) :
    Valid (singleton run source) := by
  apply planCheck_iff.mp
  simp [planCheck,singleton,h,Events.forest,Events.ranked]

end Trace
