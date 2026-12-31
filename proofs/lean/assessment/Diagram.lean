import Std
/- Directed semantic binding for straight ports on axis-aligned rounded boxes.
   The SVG extraction is in diagram/check.py. Coordinates use user units. -/
namespace Diagram

abbrev Point := Nat × Nat
abbrev Pairing := String × String
abbrev Named := String × Pairing
structure Box where
  id : String
  label : String
  x : Nat
  y : Nat
  w : Nat
  h : Nat
  rad : Nat
  title : Point
  key : Point
  deriving DecidableEq, Repr
structure Arrow where
  id : String
  start : Point
  finish : Point
  depart : Point
  approach : Point
  marked : Bool
  deriving DecidableEq, Repr
structure Drawing where
  width : Nat
  height : Nat
  boxes : List Box
  paths : List Arrow
structure Plan where
  labels : List (String × String)
  declaration : List Named
  evidence : List Pairing

def inside (b : Box) (p : Point) := decide
  (b.x < p.1 ∧ p.1 < b.x+b.w ∧ b.y < p.2 ∧ p.2 < b.y+b.h)

def port (p : Point) (b : Box) := decide
  (((p.1 = b.x ∨ p.1 = b.x + b.w) ∧ b.y + b.rad ≤ p.2 ∧ p.2 + b.rad ≤ b.y+b.h) ∨
   ((p.2 = b.y ∨ p.2 = b.y + b.h) ∧ b.x + b.rad ≤ p.1 ∧ p.1 + b.rad ≤ b.x+b.w))

def separated (a b : Box) := decide
  (a.x+a.w < b.x ∨ b.x+b.w < a.x ∨ a.y+a.h < b.y ∨ b.y+b.h < a.y)

def layout (d : Drawing) (b : Box) :=
  decide (b.x+b.w ≤ d.width ∧ b.y+b.h ≤ d.height ∧ 2*b.rad < b.w ∧ 2*b.rad < b.h) &&
  inside b b.title && inside b b.key &&
  d.boxes.all (fun a => decide (a.id = b.id) || separated a b)

def owner (bs : List Box) (p : Point) : Option String :=
  match bs.filter (port p) with
  | [b] => some b.id
  | _ => none

def normal (b : Box) (p q : Point) := decide
  ((p.1 = b.x ∧ q.1 < p.1 ∧ q.2 = p.2) ∨
   (p.1 = b.x+b.w ∧ p.1 < q.1 ∧ q.2 = p.2) ∨
   (p.2 = b.y ∧ q.2 < p.2 ∧ q.1 = p.1) ∨
   (p.2 = b.y+b.h ∧ p.2 < q.2 ∧ q.1 = p.1))

def aimed (bs : List Box) (a : Arrow) :=
  bs.all (fun b =>
    (!port a.start b || normal b a.start a.depart) &&
    (!port a.finish b || normal b a.finish a.approach))

def edge (bs : List Box) (a : Arrow) : Option Named :=
  if a.marked then do
    let l ← owner bs a.start
    let r ← owner bs a.finish
    return (a.id,l,r)
  else none

def observed (d : Drawing) := d.paths.map (edge d.boxes)
def endpoints (d : Drawing) := (observed d).filterMap (fun e => e.map Prod.snd)
def labels (d : Drawing) := d.boxes.map fun b => (b.id,b.label)
def validate (d : Drawing) (p : Plan) :=
  decide (p.evidence ≠ []) &&
  decide (d.boxes.map Box.id).Nodup &&
  decide (p.declaration.map Prod.fst).Nodup &&
  (labels d).isPerm p.labels &&
  d.boxes.all (layout d) &&
  d.paths.all (aimed d.boxes) &&
  (observed d).isPerm (p.declaration.map some) &&
  (p.declaration.map Prod.snd).isPerm p.evidence

theorem validate_iff (d : Drawing) (p : Plan) : validate d p = true ↔
    p.evidence ≠ [] ∧ (d.boxes.map Box.id).Nodup ∧ (p.declaration.map Prod.fst).Nodup ∧
    (labels d).Perm p.labels ∧ (∀ b ∈ d.boxes, layout d b = true) ∧
    (∀ a ∈ d.paths, aimed d.boxes a = true) ∧
    (observed d).Perm (p.declaration.map some) ∧
    (p.declaration.map Prod.snd).Perm p.evidence := by
  simp only [validate,Bool.and_eq_true,decide_eq_true_eq,List.isPerm_iff,List.all_eq_true,and_assoc]

theorem owner_iff (bs : List Box) (p : Point) (s : String) :
    owner bs p = some s ↔ ∃ b, bs.filter (port p) = [b] ∧ b.id = s := by
  unfold owner
  cases bs.filter (port p) with
  | nil => simp
  | cons b r => cases r <;> simp

theorem owner_unique {bs : List Box} {p : Point} {s : String} (h : owner bs p = some s) :
    ∃ b ∈ bs, port p b = true ∧ b.id = s ∧ ∀ x ∈ bs, port p x = true → x = b := by
  obtain ⟨b,e,rfl⟩ := (owner_iff _ _ _).mp h
  have g : b ∈ bs.filter (port p) := by simp [e]
  obtain ⟨m,n⟩ := List.mem_filter.mp g
  refine ⟨b,m,n,rfl,?_⟩
  intro x k q
  have j := List.mem_filter.mpr ⟨k,q⟩
  simpa [e] using j

theorem ambiguous {bs : List Box} {p : Point} {a b : Box}
    (m : a ∈ bs) (n : b ∈ bs) (x : port p a = true) (y : port p b = true)
    (diff : a ≠ b) : owner bs p = none := by
  cases h : owner bs p with
  | none => rfl
  | some k =>
    obtain ⟨_,_,_,_,u⟩ := owner_unique h
    exact False.elim (diff ((u a m x).trans (u b n y).symm))

theorem inside_not_port {a : Box} {p : Point} (h : inside a p = true) : port p a = false := by
  simp [inside] at h
  simp [port]
  omega

theorem separated_ports {a b : Box} {p : Point} (h : separated a b = true)
    (u : port p a = true) : port p b = false := by
  simp [separated,port] at *
  omega

theorem edge_iff (bs : List Box) (a : Arrow) (e : Named) :
    edge bs a = some e ↔ a.marked = true ∧ a.id = e.1 ∧
      owner bs a.start = some e.2.1 ∧ owner bs a.finish = some e.2.2 := by
  rcases e with ⟨i,l,r⟩
  unfold edge
  cases a.marked <;> cases owner bs a.start <;> cases owner bs a.finish <;>
    simp

variable {d : Drawing} {p : Plan}

theorem matched (h : validate d p = true) : (observed d).Perm (p.declaration.map some) :=
  ((validate_iff _ _).mp h).2.2.2.2.2.2.1

theorem every_path (h : validate d p = true) {a : Arrow} (m : a ∈ d.paths) :
    ∃ e ∈ p.declaration, edge d.boxes a = some e := by
  have g : edge d.boxes a ∈ observed d := List.mem_map.mpr ⟨a,m,rfl⟩
  obtain ⟨e,k,v⟩ := List.mem_map.mp ((matched h).mem_iff.mp g)
  exact ⟨e,k,v.symm⟩

theorem required_path (h : validate d p = true) {e : Named} (m : e ∈ p.declaration) :
    ∃ a ∈ d.paths, edge d.boxes a = some e := by
  have g : some e ∈ p.declaration.map some := List.mem_map.mpr ⟨e,m,rfl⟩
  exact List.mem_map.mp ((matched h).mem_iff.mpr g)

theorem port_witnesses (h : validate d p = true) {a : Arrow} (m : a ∈ d.paths) :
    a.marked = true ∧ ∃ x y, d.boxes.filter (port a.start) = [x] ∧
      d.boxes.filter (port a.finish) = [y] ∧ (a.id,x.id,y.id) ∈ p.declaration := by
  obtain ⟨e,k,v⟩ := every_path h m
  obtain ⟨mark,i,u,w⟩ := (edge_iff _ _ _).mp v
  obtain ⟨x,bx,ex⟩ := (owner_iff _ _ _).mp u
  obtain ⟨y,byy,ey⟩ := (owner_iff _ _ _).mp w
  exact ⟨mark,x,y,bx,byy,by rw [i,ex,ey]; exact k⟩

theorem directed (h : validate d p = true) : (endpoints d).Perm p.evidence := by
  have a := (matched h).filterMap (fun e => e.map Prod.snd)
  have g : (endpoints d).Perm (p.declaration.map Prod.snd) := by
    simpa [endpoints,List.filterMap_map,Function.comp_def] using a
  exact g.trans ((validate_iff _ _).mp h).2.2.2.2.2.2.2

theorem multiplicity (h : validate d p = true) (e : Pairing) :
    (endpoints d).count e = p.evidence.count e := (directed h).count_eq e

theorem cardinality (h : validate d p = true) : d.paths.length = p.evidence.length := by
  have a := (matched h).length_eq
  have b := ((validate_iff _ _).mp h).2.2.2.2.2.2.2.length_eq
  simp [observed] at a b
  exact a.trans b

theorem no_extra (h : validate d p = true) (a : Arrow) :
    validate {d with paths := a::d.paths} p ≠ true := by
  intro g
  have x := cardinality h
  have y := cardinality g
  simp [x] at y

theorem marker_required {a : Arrow} (m : a ∈ d.paths) (bad : a.marked = false) :
    validate d p = false := by
  cases e : validate d p with
  | false => rfl
  | true =>
    have w := (port_witnesses e m).1
    simp [bad] at w

theorem exclusive {q : Plan} (h : validate d p = true) (g : validate d q = true) :
    p.evidence.Perm q.evidence := (directed h).symm.trans (directed g)

theorem order_irrelevant (h : validate d p = true) {xs : List Arrow} (r : xs.Perm d.paths) :
    validate {d with paths := xs} p = true := by
  obtain ⟨a,b,c,l,q,z,j,k⟩ := (validate_iff _ _).mp h
  exact (validate_iff _ _).mpr ⟨a,b,c,l,q,fun x m => z x (r.mem_iff.mp m),(r.map (edge d.boxes)).trans j,k⟩

def base : Drawing :=
  ⟨412,334,[
    ⟨"TEST_ROWS", "Row test", 28, 54, 132, 68, 6, (64, 79), (64, 104)⟩,
    ⟨"TEST_NUMBERS", "Number test", 28, 146, 132, 68, 6, (64, 171), (64, 196)⟩,
    ⟨"REQ_INDEX", "Row identifiers", 236, 54, 148, 68, 6, (272, 79), (272, 104)⟩,
    ⟨"REQ_EMPTY", "Empty cells", 236, 146, 148, 68, 6, (272, 171), (272, 196)⟩,
    ⟨"REQ_ROUND", "Exact integers", 236, 238, 148, 68, 6, (272, 263), (272, 288)⟩],
   [
    ⟨"e1", (160, 88), (236, 88), (236, 88), (160, 88), true⟩,
    ⟨"e3", (160, 169), (236, 100), (192, 169), (208, 100), true⟩,
    ⟨"e4", (160, 191), (236, 272), (192, 191), (208, 272), true⟩,
    ⟨"e2", (94, 122), (310, 146), (94, 128), (310, 140), true⟩]⟩
def basePlan : Plan :=
  ⟨[
    ("TEST_ROWS", "Row test"),
    ("TEST_NUMBERS", "Number test"),
    ("REQ_INDEX", "Row identifiers"),
    ("REQ_EMPTY", "Empty cells"),
    ("REQ_ROUND", "Exact integers")],
   [
    ("e1", "TEST_ROWS", "REQ_INDEX"),
    ("e2", "TEST_ROWS", "REQ_EMPTY"),
    ("e3", "TEST_NUMBERS", "REQ_INDEX"),
    ("e4", "TEST_NUMBERS", "REQ_ROUND")],
   [
    ("TEST_ROWS", "REQ_INDEX"),
    ("TEST_ROWS", "REQ_EMPTY"),
    ("TEST_NUMBERS", "REQ_INDEX"),
    ("TEST_NUMBERS", "REQ_ROUND")]⟩
def baseSource : List Pairing := [
    ("TEST_ROWS", "REQ_INDEX"),
    ("TEST_ROWS", "REQ_EMPTY"),
    ("TEST_NUMBERS", "REQ_INDEX"),
    ("TEST_NUMBERS", "REQ_ROUND")]

def swap : Drawing :=
  ⟨428,334,[
    ⟨"TEST_ROWS", "Row test", 28, 54, 132, 68, 6, (64, 79), (64, 104)⟩,
    ⟨"TEST_NUMBERS", "Number test", 28, 146, 132, 68, 6, (64, 171), (64, 196)⟩,
    ⟨"REQ_INDEX", "Row identifiers", 252, 54, 148, 68, 6, (288, 79), (288, 104)⟩,
    ⟨"REQ_EMPTY", "Empty cells", 252, 146, 148, 68, 6, (288, 171), (288, 196)⟩,
    ⟨"REQ_ROUND", "Exact integers", 252, 238, 148, 68, 6, (288, 263), (288, 288)⟩],
   [
    ⟨"e1", (160, 88), (252, 88), (252, 88), (160, 88), true⟩,
    ⟨"e4", (160, 180), (252, 180), (252, 180), (160, 180), true⟩,
    ⟨"e3", (160, 168), (252, 100), (204, 168), (220, 100), true⟩,
    ⟨"e2", (160, 100), (252, 272), (192, 100), (192, 272), true⟩]⟩
def swapPlan : Plan :=
  ⟨[
    ("TEST_ROWS", "Row test"),
    ("TEST_NUMBERS", "Number test"),
    ("REQ_INDEX", "Row identifiers"),
    ("REQ_EMPTY", "Empty cells"),
    ("REQ_ROUND", "Exact integers")],
   [
    ("e1", "TEST_ROWS", "REQ_INDEX"),
    ("e2", "TEST_ROWS", "REQ_ROUND"),
    ("e3", "TEST_NUMBERS", "REQ_INDEX"),
    ("e4", "TEST_NUMBERS", "REQ_EMPTY")],
   [
    ("TEST_ROWS", "REQ_INDEX"),
    ("TEST_ROWS", "REQ_ROUND"),
    ("TEST_NUMBERS", "REQ_INDEX"),
    ("TEST_NUMBERS", "REQ_EMPTY")]⟩
def swapSource : List Pairing := [
    ("TEST_ROWS", "REQ_INDEX"),
    ("TEST_ROWS", "REQ_ROUND"),
    ("TEST_NUMBERS", "REQ_INDEX"),
    ("TEST_NUMBERS", "REQ_EMPTY")]



theorem normal_incidence (h : validate d p = true) {a : Arrow} (m : a ∈ d.paths)
    {b : Box} (n : b ∈ d.boxes) :
    (port a.start b = true → normal b a.start a.depart = true) ∧
    (port a.finish b = true → normal b a.finish a.approach = true) := by
  have g := ((validate_iff _ _).mp h).2.2.2.2.2.1 a m
  have w := List.all_eq_true.mp g b n
  simp at w
  constructor
  · intro x; simpa [x] using w.1
  · intro x; simpa [x] using w.2

theorem outward {b : Box} {p q : Point} (h : normal b p q = true) : inside b q = false := by
  simp [normal,inside] at *
  omega

theorem displayed_labels (h : validate d p = true) (b : Box) (m : b ∈ d.boxes) :
    (b.id,b.label) ∈ p.labels ∧ inside b b.title = true ∧ inside b b.key = true := by
  have g := ((validate_iff _ _).mp h).2.2.2
  have u := g.2.1 b m
  simp only [layout,Bool.and_eq_true] at u
  exact ⟨g.1.mem_iff.mp (List.mem_map.mpr ⟨b,m,rfl⟩),u.1.1.2,u.1.2⟩

theorem base_checked : validate base basePlan = true := by decide +kernel
theorem swap_checked : validate swap swapPlan = true := by decide +kernel

theorem base_origin : (endpoints base).Perm baseSource := by
  exact (directed base_checked).trans (show basePlan.evidence.Perm baseSource from .refl _)

theorem swap_origin : (endpoints swap).Perm swapSource := by
  exact (directed swap_checked).trans (show swapPlan.evidence.Perm swapSource from .refl _)

theorem identical_degrees (k : String) :
    ((endpoints base).map Prod.fst).count k = ((endpoints swap).map Prod.fst).count k ∧
    ((endpoints base).map Prod.snd).count k = ((endpoints swap).map Prod.snd).count k := by
  have s : (baseSource.map Prod.fst).isPerm (swapSource.map Prod.fst) = true := by decide +kernel
  have t : (baseSource.map Prod.snd).isPerm (swapSource.map Prod.snd) = true := by decide +kernel
  exact ⟨(((base_origin.map Prod.fst).trans (List.isPerm_iff.mp s)).trans
            (swap_origin.map Prod.fst).symm).count_eq k,
         (((base_origin.map Prod.snd).trans (List.isPerm_iff.mp t)).trans
            (swap_origin.map Prod.snd).symm).count_eq k⟩

theorem disagreement : ¬basePlan.evidence.Perm swapPlan.evidence := by
  intro g
  have v := g.count_eq ("TEST_ROWS","REQ_EMPTY")
  have ne : basePlan.evidence.count ("TEST_ROWS","REQ_EMPTY") ≠
      swapPlan.evidence.count ("TEST_ROWS","REQ_EMPTY") := by decide +kernel
  exact ne v

theorem swap_rejected : validate swap basePlan ≠ true :=
  fun h => disagreement (exclusive h swap_checked)

theorem base_rejected : validate base swapPlan ≠ true :=
  fun h => disagreement (exclusive base_checked h)

theorem no_common_plan : ¬ ∃ p : Plan, validate base p = true ∧ validate swap p = true := by
  rintro ⟨q,a,b⟩
  exact disagreement ((exclusive base_checked a).trans (exclusive b swap_checked))

def alterHead (d : Drawing) (f : Arrow → Arrow) := {d with paths := d.paths.modify 0 f}

example : validate (alterHead base fun a => {a with marked := false}) basePlan = false := by decide +kernel
example : validate (alterHead base fun a => {a with finish := (235,88)}) basePlan = false := by decide +kernel
example : validate (alterHead base fun a => {a with approach := (254,88)}) basePlan = false := by decide +kernel
example : validate (alterHead swap fun a => {a with id := "e2"}) swapPlan = false := by decide +kernel
example : validate (alterHead swap fun a => {a with start := (28,54)}) swapPlan = false := by decide +kernel
example : validate {base with width := 382} basePlan = false := by decide +kernel
example : validate {swap with paths := swap.paths.reverse} swapPlan = true := by decide +kernel
example : validate {base with boxes := base.boxes.modify 0 (fun b => {b with label := "Number test"})}
    basePlan = false := by decide +kernel

end Diagram
