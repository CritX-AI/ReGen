import Trace
import Contracts
/- Positive receipts identify the complete valid plan up to list order.
   This includes unreported forest depths and the approved population. -/
namespace TraceIdentity
open Trace

variable {p q : Plan} {e f : Evidence}

structure SamePlan (p q : Plan) : Prop where
  scope : p.scope = q.scope
  run : p.run = q.run
  source : p.source = q.source
  approved : p.approved.Perm q.approved
  items : p.items.Perm q.items
  edges : p.edges.Perm q.edges

theorem same_parents (h : accept p e = true) (g : accept q e = true)
    {i j : Events.Item} (hi : i ∈ p.items) (hj : j ∈ q.items) (key : i.key = j.key) :
    i.parent = j.parent := by
  have seen := (Events.positive_member (execution h) hi).1
  rw [key] at seen
  exact Events.parent_identity (Events.credit_iff.mp (execution g)).1 hj seen

theorem same_depth (h : accept p e = true) (g : accept q e = true)
    {i j : Events.Item} (hi : i ∈ p.items) (hj : j ∈ q.items) (key : i.key = j.key) :
    i.depth = j.depth := by
  have a := (accept_iff.mp h).1.forest
  have b := (accept_iff.mp g).1.forest
  suffices ∀ n : Nat, ∀ x ∈ p.items, x.depth = n →
      ∀ y ∈ q.items, x.key = y.key → x.depth = y.depth from this _ i hi rfl j hj key
  intro n
  induction n with
  | zero =>
    intro x hx xd y hy xy
    cases ex : x.parent with
    | none =>
      have ey := (same_parents h g hx hy xy).symm.trans ex
      exact xd.trans (Events.root_depth b hy ey).symm
    | some k =>
      obtain ⟨_,_,_,dep⟩ := Events.parent_exists a hx ex
      omega
  | succ n ih =>
    intro x hx xd y hy xy
    cases ex : x.parent with
    | none =>
      have := Events.root_depth a hx ex
      omega
    | some k =>
      have ey := (same_parents h g hx hy xy).symm.trans ex
      obtain ⟨u,hu,ku,du⟩ := Events.parent_exists a hx ex
      obtain ⟨v,hv,kv,dv⟩ := Events.parent_exists b hy ey
      have := ih u hu (by omega) v hv (ku.trans kv.symm)
      omega

theorem reconstruct_item (h : accept p e = true) (g : accept q e = true)
    {i : Events.Item} (hi : i ∈ p.items) : i ∈ q.items := by
  obtain ⟨j,hj,hk,hp⟩ := Events.planned_start (Events.credit_iff.mp (execution g)).1
    (Events.positive_member (execution h) hi).1
  have hd := same_depth h g hi hj hk.symm
  have eq : j = i := by
    cases i
    cases j
    simp_all only
  exact eq ▸ hj

theorem items_nodup (hp : Valid p) : p.items.Nodup := by
  have a := (Events.forest_iff.mp hp.forest).2.1
  unfold List.Nodup at a
  rw [List.pairwise_map] at a
  exact a.imp (fun ne eq => ne (congrArg Events.Item.key eq))

theorem reconstruct_forest (h : accept p e = true) (g : accept q e = true) :
    p.items.Perm q.items := by
  apply (List.perm_ext_iff_of_nodup (items_nodup (accept_iff.mp h).1)
    (items_nodup (accept_iff.mp g).1)).mpr
  exact fun _ => ⟨reconstruct_item h g, reconstruct_item g h⟩

theorem reconstruct_targets (hp : Valid p) (hq : Valid q) (he : p.edges.Perm q.edges) :
    p.approved.Perm q.approved := by
  apply (List.perm_ext_iff_of_nodup hp.distinct hq.distinct).mpr
  intro a
  rw [approved_iff hp, approved_iff hq]
  exact ⟨fun ⟨x,hx,t⟩ => ⟨x,he.subset hx,t⟩,fun ⟨x,hx,t⟩ => ⟨x,he.symm.subset hx,t⟩⟩

theorem identifiable (h : accept p e = true) (g : accept q e = true) : SamePlan p q := by
  obtain ⟨r,hr⟩ := has_observation h
  obtain ⟨s,t,u,_⟩ := context h hr
  obtain ⟨s',t',u',_⟩ := context g hr
  have he := (lookup_directed h).symm.trans (lookup_directed g)
  exact ⟨s.symm.trans s', t.symm.trans t', u.symm.trans u',
    reconstruct_targets (accept_iff.mp h).1 (accept_iff.mp g).1 he, reconstruct_forest h g, he⟩

theorem forest_invariant (hp : Valid p) (same : SamePlan p q) :
    Events.forest q.items = true := by
  obtain ⟨hne,hn,hr⟩ := Events.forest_iff.mp hp.forest
  apply Events.forest_iff.mpr
  refine ⟨List.length_pos_iff.mp (same.items.length_eq ▸ List.length_pos_iff.mpr hne),
    (same.items.map Events.Item.key).nodup_iff.mp hn,?_⟩
  intro i hi
  have hx := hr i (same.items.symm.subset hi)
  cases eq : i.parent with
  | none => simpa [Events.ranked,eq] using hx
  | some k =>
    obtain ⟨j,hj,hk,hd⟩ := Events.parent_exists hp.forest (same.items.symm.subset hi) eq
    simp only [Events.ranked,eq,List.any_eq_true,decide_eq_true_eq]
    exact ⟨j,same.items.subset hj,hk,hd⟩

theorem valid_invariant (hp : Valid p) (same : SamePlan p q) : Valid q := by
  refine ⟨same.source ▸ hp.source,?_,same.approved.nodup_iff.mp hp.distinct,
          forest_invariant hp same,?_,(same.edges.map Edge.serial).nodup_iff.mp hp.serials,?_,?_⟩
  · rw [← List.length_pos_iff, ← same.approved.length_eq]
    exact List.length_pos_iff.mpr hp.population
  · exact fun i hi => (hp.current i (same.items.symm.subset hi)).trans same.run
  · intro x hx
    obtain ⟨k,t⟩ := hp.typed x (same.edges.symm.subset hx)
    exact ⟨(same.items.map Events.Item.key).subset k,same.approved.subset t⟩
  · intro a ha
    obtain ⟨x,hx,t⟩ := hp.total a (same.approved.symm.subset ha)
    exact ⟨x,same.edges.subset hx,t⟩

theorem transfer (h : accept p e = true) (same : SamePlan p q) : accept q e = true := by
  obtain ⟨hp,hr,he⟩ := accept_iff.mp h
  have hb : bind p = bind q := by
    funext x
    simp [Trace.bind,same.source,same.run,same.scope]
  have ht := (same.items.map (fun i => Events.Token.start i.key i.parent)).append
    (same.items.map (fun i => Events.Token.finish i.key))
  rw [hb] at hr
  exact accept_iff.mpr ⟨valid_invariant hp same, hr.trans (same.edges.map (bind q)),
    he.trans (ht.map (Events.label .pass))⟩

theorem reuse_iff (h : accept p e = true) : accept q e = true ↔ SamePlan p q :=
  ⟨identifiable h,transfer h⟩

theorem overlap_iff : (∃ e, accept p e = true ∧ accept q e = true) ↔
    Valid p ∧ SamePlan p q := by
  constructor
  · rintro ⟨e,h,g⟩
    exact ⟨(accept_iff.mp h).1,identifiable h g⟩
  · rintro ⟨hp,eq⟩
    exact ⟨canonical p,realizable hp,transfer (realizable hp) eq⟩

theorem stale_revision (h : accept p e = true) (stale : p.scope.revision ≠ q.scope.revision) :
    accept q e = false := by
  apply Bool.eq_false_iff.mpr
  exact fun g => stale (congrArg Scope.revision (identifiable h g).scope)

theorem reordering (p : Plan) (hr : (observed e.rows).Perm (observed f.rows))
    (he : e.events.Perm f.events) : accept p e = accept p f := by
  apply Bool.eq_iff_iff.mpr
  rw [accept_iff,accept_iff]
  exact ⟨fun ⟨hp,r,a⟩ => ⟨hp,hr.symm.trans r,he.symm.trans a⟩,
         fun ⟨hp,r,a⟩ => ⟨hp,hr.trans r,he.trans a⟩⟩

theorem inference_empty (xs : List Observation) : observed (xs.map Row.inferred) = [] := by
  apply List.filterMap_eq_nil_iff.mpr
  intro a ha
  obtain ⟨_,_,rfl⟩ := List.mem_map.mp ha
  rfl

theorem cannot_infer (p : Plan) (e : Evidence) (xs : List Observation) :
    accept p {e with rows := xs.map Row.inferred} = false := by
  apply Bool.eq_false_iff.mpr
  intro h
  obtain ⟨r,hr⟩ := has_observation h
  change r ∈ observed (xs.map Row.inferred) at hr
  rw [inference_empty] at hr
  contradiction

theorem derivation_invariant (p : Plan) (e : Evidence) (xs : List Observation) :
    accept p {e with rows := e.rows ++ xs.map Row.inferred} = accept p e := by
  refine reordering p ?_ (List.Perm.refl _)
  change (observed (e.rows ++ xs.map Row.inferred)).Perm (observed e.rows)
  rw [observed,List.filterMap_append]
  change (observed e.rows ++ observed (xs.map Row.inferred)).Perm (observed e.rows)
  rw [inference_empty,List.append_nil]

def eraseOrigin : Row → Observation
  | .recorded r | .inferred r => r

def merged (e : Evidence) := (e.rows.map eraseOrigin,e.events)

theorem no_merged_classifier (hp : Valid p) :
    ¬ Contracts.Determines merged (accept p) := by
  intro success
  let f : Evidence := {canonical p with rows := (p.edges.map (bind p)).map Row.inferred}
  have eq : merged (canonical p) = merged f := by
    simp [merged,f,canonical,List.map_map,Function.comp_def,eraseOrigin]
  have x := success _ _ eq
  have y : accept p f = false := cannot_infer p (canonical p) _
  rw [realizable hp, y] at x
  contradiction

theorem no_inference_reader (hp : Valid p) :
    ¬ ∃ read : List Observation × List Events.Event → Option Bool,
      ∀ e, read (merged e) = some (accept p e) :=
  fun h => no_merged_classifier hp ((Contracts.factor_iff _ _).mpr h)

theorem no_positive_extension (h : accept p e = true) {rs : List Row}
    (more : observed rs ≠ []) : accept p {e with rows := e.rows ++ rs} = false := by
  apply Bool.eq_false_iff.mpr
  intro g
  have h₁ := (accept_iff.mp h).2.1.length_eq
  have h₂ := (accept_iff.mp g).2.1.length_eq
  change (observed (e.rows ++ rs)).length = _ at h₂
  rw [observed,List.filterMap_append,List.length_append] at h₂
  unfold observed at more h₁
  have := List.length_pos_iff.mpr more
  omega

end TraceIdentity
