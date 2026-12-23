import ExactCases
import Machine
/- A tolerance is an authorization on a stated decision, never a proof
   of exact value preservation. Both operands can vary independently. -/
namespace ExactBridge
open Exact ExactWire ExactRound ExactGate

structure Interval where
  lo : Q
  hi : Q
  order : below lo hi

def Inside (I : Interval) (v : Q) : Prop := below I.lo v ∧ below v I.hi
def enclosed (I : Interval) (v : Q) := cut I.lo v && cut v I.hi

def hull (x y : Q) : Interval :=
  if g : cut x y = true then ⟨x,y,(cut_iff _ _).mp g⟩
  else ⟨y,x,by
    have := mt (cut_iff _ _).mpr g
    unfold below at *
    omega⟩

theorem enclosed_iff (I : Interval) (v : Q) : enclosed I v = true ↔ Inside I v := by
  simp [enclosed,Inside,cut_iff]

theorem low (I : Interval) : Inside I I.lo := ⟨below_refl _,I.order⟩
theorem high (I : Interval) : Inside I I.hi := ⟨I.order,below_refl _⟩

theorem hull_covers (x y : Q) : Inside (hull x y) x ∧ Inside (hull x y) y := by
  unfold hull
  split
  · exact ⟨low _,high _⟩
  · exact ⟨high _,low _⟩

theorem hull_min {x y : Q} {I : Interval} (hx : Inside I x) (hy : Inside I y) :
    ∀ z, Inside (hull x y) z → Inside I z := by
  intro z h
  unfold hull at h
  split at h
  · exact ⟨below_trans hx.1 h.1,below_trans h.2 hy.2⟩
  · exact ⟨below_trans hy.1 h.1,below_trans h.2 hx.2⟩

def Uniform {α : Type} (f : Q → Q → α) (I J : Interval) : Prop :=
  ∀ x y u v, Inside I x → Inside J y → Inside I u → Inside J v → f x y = f u v

theorem narrow {α : Type} {f : Q → Q → α} {I J A B : Interval}
    (h : Uniform f I J) (le : ∀ x, Inside A x → Inside I x)
    (re : ∀ y, Inside B y → Inside J y) : Uniform f A B :=
  fun x y u v a b c d => h x y u v (le _ a) (re _ b) (le _ c) (re _ d)

theorem hull_iff {α : Type} (f : Q → Q → α) (x y u v : Q) :
    Uniform f (hull x u) (hull y v) ↔
    ∃ I J, Inside I x ∧ Inside I u ∧ Inside J y ∧ Inside J v ∧ Uniform f I J := by
  constructor
  · intro h
    exact ⟨_,_,(hull_covers x u).1,(hull_covers x u).2,
      (hull_covers y v).1,(hull_covers y v).2,h⟩
  · rintro ⟨_,_,a,b,c,d,h⟩
    exact narrow h (hull_min a b) (hull_min c d)

theorem flip_uniform {α : Type} (f : Q → Q → α) (I J : Interval) :
    Uniform (fun x y => f y x) I J ↔ Uniform f J I :=
  ⟨fun h x y u v a b c d => h y x v u b a d c,
   fun h x y u v a b c d => h y x v u b a d c⟩

theorem complement (f : Q → Q → Bool) (I J : Interval) :
    Uniform (fun x y => !(f x y)) I J ↔ Uniform f I J :=
  ⟨fun h x y u v a b c d => Bool.not_inj (h x y u v a b c d),
   fun h x y u v a b c d => congrArg (!·) (h x y u v a b c d)⟩

def corners (I J : Interval) := decide (cut I.lo J.hi = cut I.hi J.lo)

theorem between {I J : Interval} {x y : Q} (hx : Inside I x) (hy : Inside J y)
    (e : cut I.lo J.hi = cut I.hi J.lo) : cut x y = cut I.lo J.hi := by
  apply Bool.eq_iff_iff.mpr
  constructor
  · intro h
    exact (cut_iff _ _).mpr (below_trans hx.1 (below_trans ((cut_iff _ _).mp h) hy.2))
  · intro h
    exact (cut_iff _ _).mpr (below_trans hx.2 (below_trans ((cut_iff _ _).mp (e.symm.trans h)) hy.1))

theorem corners_iff (I J : Interval) : corners I J = true ↔ Uniform cut I J := by
  simp only [corners,decide_eq_true_eq]
  exact ⟨fun e _ _ _ _ a b c d => (between a b e).trans (between c d e).symm,
    fun h => h _ _ _ _ (low I) (high J) (high I) (low J)⟩

def coincidence (I J : Interval) :=
  !(cut I.lo J.hi) || !(cut J.lo I.hi) || (cut I.hi J.lo && cut J.hi I.lo)

theorem overlap {I J : Interval} (a : below I.lo J.hi) (b : below J.lo I.hi) :
    ∃ q, Inside I q ∧ Inside J q := by
  have t : below I.lo J.lo ∨ below J.lo I.lo := Int.le_total _ _
  rcases t with x|y
  · exact ⟨J.lo,⟨x,b⟩,low J⟩
  · exact ⟨I.lo,low I,⟨y,a⟩⟩

theorem between_equal {I J : Interval} {x y : Q} (a : below I.hi J.lo)
    (b : below J.hi I.lo) (hx : Inside I x) (hy : Inside J y) : same x y :=
  (below_both _ _).mpr ⟨below_trans hx.2 (below_trans a hy.1),
    below_trans hy.2 (below_trans b hx.1)⟩

theorem separated {I J : Interval} {x y : Q} (hx : Inside I x) (hy : Inside J y)
    (bad : ¬ below I.lo J.hi ∨ ¬ below J.lo I.hi) : agrees x y = false := by
  apply Bool.eq_false_iff.mpr
  intro h
  have e := (below_both _ _).mp ((agrees_iff _ _).mp h)
  exact bad.elim (fun f => f (below_trans hx.1 (below_trans e.1 hy.2)))
    (fun f => f (below_trans hy.1 (below_trans e.2 hx.2)))

theorem coincidence_iff (I J : Interval) :
    coincidence I J = true ↔ Uniform agrees I J := by
  simp only [coincidence,Bool.or_eq_true,Bool.not_eq_true',Bool.and_eq_true,
    Bool.eq_false_iff,ne_eq,cut_iff]
  constructor
  · intro h x y u v a b c d
    rcases h with bad|⟨l,r⟩
    · exact (separated a b bad).trans (separated c d bad).symm
    · exact ((agrees_iff _ _).mpr (between_equal l r a b)).trans
        ((agrees_iff _ _).mpr (between_equal l r c d)).symm
  · intro h
    by_cases a : below I.lo J.hi
    · by_cases b : below J.lo I.hi
      · obtain ⟨q,m,n⟩ := overlap a b
        have eq : agrees q q = true := (agrees_iff _ _).mpr (same_refl _)
        have u := (agrees_iff _ _).mp ((h _ _ q q (high I) (low J) m n).trans eq)
        have v := (agrees_iff _ _).mp ((h _ _ q q (low I) (high J) m n).trans eq)
        exact .inr ⟨((below_both _ _).mp u).1,((below_both _ _).mp v).2⟩
      · exact .inl (.inr b)
    · exact .inl (.inl a)

inductive Branch where
  | eq | ne | lt | le | gt | ge
  deriving DecidableEq

def branch : Branch → Q → Q → Bool
  | .eq => agrees
  | .ne => fun x y => !(agrees x y)
  | .lt => fun x y => !(cut y x)
  | .le => cut
  | .gt => fun x y => !(cut x y)
  | .ge => fun x y => cut y x

def authorize (I J : Interval) : Branch → Bool
  | .eq | .ne => coincidence I J
  | .lt | .ge => corners J I
  | .le | .gt => corners I J

theorem authorize_iff (I J : Interval) (p : Branch) :
    authorize I J p = true ↔ Uniform (branch p) I J := by
  cases p with
  | eq => exact coincidence_iff I J
  | ne => exact (coincidence_iff I J).trans (complement agrees I J).symm
  | lt => exact ((corners_iff J I).trans (flip_uniform cut I J).symm).trans (complement (fun x y => cut y x) I J).symm
  | le => exact corners_iff I J
  | gt => exact (corners_iff I J).trans (complement cut I J).symm
  | ge => exact (corners_iff J I).trans (flip_uniform cut I J).symm

def six (x y : Q) :=
  [branch .eq x y, branch .ne x y, branch .lt x y,
   branch .le x y, branch .gt x y, branch .ge x y]

theorem six_integer (x y : Int) :
    six (integer x) (integer y) = RecoveredNumbers.flags x y := by
  simp [six,branch,agrees,cut,integer,RecoveredNumbers.flags]
  by_cases a : x = y <;> by_cases b : x ≤ y <;> by_cases c : y ≤ x <;>
    simp_all <;> omega

theorem same_cuts {x y u v : Q} :
    six x y = six u v ↔ cut x y = cut u v ∧ cut y x = cut v u := by
  simp only [six,branch,List.cons.injEq]
  constructor
  · intro h
    exact ⟨h.2.2.2.1,h.2.2.2.2.2.1⟩
  · rintro ⟨a,b⟩
    have c : agrees x y = agrees u v := by
      apply Bool.eq_iff_iff.mpr
      simp only [agrees_iff,below_both,← cut_iff,a,b]
    simp [a,b,c]

def full (I J : Interval) := corners I J && corners J I

theorem full_iff (I J : Interval) : full I J = true ↔ Uniform six I J := by
  rw [full,Bool.and_eq_true,corners_iff,corners_iff]
  constructor
  · rintro ⟨x,y⟩ _ _ _ _ a b c d
    exact same_cuts.mpr ⟨x _ _ _ _ a b c d,y _ _ _ _ b a d c⟩
  · intro h
    exact ⟨fun _ _ _ _ a b c d => (same_cuts.mp (h _ _ _ _ a b c d)).1,
      fun _ _ _ _ a b c d => (same_cuts.mp (h _ _ _ _ b a d c)).2⟩

theorem full_implies (I J : Interval) (h : full I J = true) (p : Branch) :
    authorize I J p = true := by
  apply (authorize_iff _ _ _).mpr
  intro x y u v a b c d
  have f := (full_iff I J).mp h x y u v a b c d
  simp only [six,List.cons.injEq] at f
  cases p <;> grind

/- The source tokens and both receiving observations are bound to two
   independently reviewed artifacts. A branch license is narrower than
   exact equality of either readback. -/
structure Receipt where
  token : Bytes
  input : Bytes
  exitCode : Nat
  product : Bytes
  channel : Reading
  reference : Q

def received (r : Receipt) := readValue r.channel

def audit (r : Receipt) :=
  review r.token r.input r.exitCode (.installed r.product r.channel r.reference)

def grounded (n : Int) (r : Receipt) :=
  agrees (integer n) r.reference &&
  decide (audit r = .exactValue ∨ audit r = .inexactValue)

def Grounded (n : Int) (r : Receipt) : Prop :=
  ∃ t, Evidence r.token r.input r.exitCode r.product r.channel r.reference t ∧
       same (integer n) (value t)

theorem grounded_iff (n : Int) (r : Receipt) : grounded n r = true ↔ Grounded n r := by
  simp only [grounded,Bool.and_eq_true,agrees_iff,decide_eq_true_eq]
  simp only [audit,review_exact,review_inexact]
  constructor
  · rintro ⟨eq,h⟩
    rcases h with ⟨t,e,_⟩|⟨t,e,_⟩ <;>
      exact ⟨t,e,same_trans eq (same_symm e.2.2.2.2.1)⟩
  · rintro ⟨t,e,eq⟩
    refine ⟨same_trans eq e.2.2.2.2.1,?_⟩
    by_cases h : same (value t) (readValue r.channel)
    · exact .inl ⟨t,e,h⟩
    · exact .inr ⟨t,e,h⟩

theorem grounded_exact {n : Int} {r : Receipt} (h : grounded n r = true)
    (k : audit r = .exactValue) : same (integer n) (received r) := by
  obtain ⟨_,e,g⟩ := (review_exact _ _ _ _ _ _).mp k
  have eq := (agrees_iff _ _).mp (Bool.and_eq_true _ _ |>.mp h).1
  exact same_trans eq (same_trans (same_symm e.2.2.2.2.1) g)

inductive Policy where
  | one (p : Branch)
  | all

def permit (I J : Interval) : Policy → Bool
  | .one p => authorize I J p
  | .all => full I J

def Guaranteed (I J : Interval) : Policy → Prop
  | .one p => Uniform (branch p) I J
  | .all => Uniform six I J

theorem permit_iff (I J : Interval) (p : Policy) :
    permit I J p = true ↔ Guaranteed I J p := by
  cases p with
  | one p => exact authorize_iff _ _ _
  | all => exact full_iff _ _

structure PageCase where
  term : Machine.Expr
  capacity : Nat
  threshold : Int
  shown : Int
  flags : List Bool
  resultDoc : Receipt
  thresholdDoc : Receipt

def guarded (x : PageCase) (I J : Interval) (p : Policy) :=
  Machine.page x.capacity x.term x.threshold x.shown x.flags &&
  grounded x.shown x.resultDoc && grounded x.threshold x.thresholdDoc &&
  enclosed I (integer x.shown) && enclosed I (received x.resultDoc) &&
  enclosed J (integer x.threshold) && enclosed J (received x.thresholdDoc) &&
  permit I J p

structure Justified (x : PageCase) (I J : Interval) (p : Policy) : Prop where
  stack : Machine.space x.term ≤ x.capacity
  result : Machine.Meaning x.term x.shown
  display : x.flags = RecoveredNumbers.flags x.shown x.threshold
  first : Grounded x.shown x.resultDoc
  second : Grounded x.threshold x.thresholdDoc
  plannedValue : Inside I (integer x.shown)
  actualValue : Inside I (received x.resultDoc)
  plannedLimit : Inside J (integer x.threshold)
  actualLimit : Inside J (received x.thresholdDoc)
  guarantee : Guaranteed I J p

theorem guarded_iff (x : PageCase) (I J : Interval) (p : Policy) :
    guarded x I J p = true ↔ Justified x I J p := by
  simp only [guarded,Bool.and_eq_true,Machine.page_iff,grounded_iff,enclosed_iff,
    permit_iff,and_assoc]
  constructor
  · rintro ⟨a,b,c,d,e,f,g,h,i,j⟩
    exact ⟨a,b,c,d,e,f,g,h,i,j⟩
  · rintro ⟨a,b,c,d,e,f,g,h,i,j⟩
    exact ⟨a,b,c,d,e,f,g,h,i,j⟩

theorem branch_transfer {x : PageCase} {I J : Interval} {p : Branch}
    (h : guarded x I J (.one p) = true) :
    branch p (integer x.shown) (integer x.threshold) =
      branch p (received x.resultDoc) (received x.thresholdDoc) := by
  have g := (guarded_iff _ _ _ _).mp h
  exact g.guarantee _ _ _ _ g.plannedValue g.plannedLimit g.actualValue g.actualLimit

theorem full_transfer {x : PageCase} {I J : Interval}
    (h : guarded x I J .all = true) :
    Machine.Meaning x.term x.shown ∧
    x.flags = six (received x.resultDoc) (received x.thresholdDoc) := by
  have g := (guarded_iff _ _ _ _).mp h
  refine ⟨g.result,?_⟩
  rw [g.display,← six_integer]
  exact g.guarantee _ _ _ _ g.plannedValue g.plannedLimit g.actualValue g.actualLimit

theorem any_denotation {x : PageCase} {I J : Interval} {z : Int}
    (h : guarded x I J .all = true) (m : Machine.Meaning x.term z) :
    RecoveredNumbers.flags z x.threshold =
      six (received x.resultDoc) (received x.thresholdDoc) := by
  have g := (guarded_iff _ _ _ _).mp h
  rw [Machine.deterministic m g.result,← g.display]
  exact (full_transfer h).2

theorem one_from_all {x : PageCase} {I J : Interval}
    (h : guarded x I J .all = true) (p : Branch) : guarded x I J (.one p) = true := by
  have g := (guarded_iff _ _ _ _).mp h
  exact (guarded_iff _ _ _ _).mpr ⟨g.stack,g.result,g.display,g.first,g.second,
    g.plannedValue,g.actualValue,g.plannedLimit,g.actualLimit,
    (authorize_iff I J p).mp (full_implies I J ((full_iff I J).mpr g.guarantee) p)⟩

def resultHull (x : PageCase) := hull (integer x.shown) (received x.resultDoc)
def limitHull (x : PageCase) := hull (integer x.threshold) (received x.thresholdDoc)
def feasible (x : PageCase) (p : Policy) := guarded x (resultHull x) (limitHull x) p

theorem guaranteed_narrow {A B I J : Interval} {p : Policy}
    (g : Guaranteed I J p)
    (a : ∀ x, Inside A x → Inside I x)
    (b : ∀ y, Inside B y → Inside J y) : Guaranteed A B p := by
  cases p with
  | one p => exact narrow (f := branch p) g a b
  | all => exact narrow (f := six) g a b

theorem feasible_iff (x : PageCase) (p : Policy) :
    feasible x p = true ↔ ∃ I J, Justified x I J p := by
  constructor
  · exact fun h => ⟨_,_,(guarded_iff _ _ _ _).mp h⟩
  · rintro ⟨I,J,g⟩
    apply (guarded_iff x (resultHull x) (limitHull x) p).mpr
    exact ⟨g.stack,g.result,g.display,g.first,g.second,
      (hull_covers _ _).1,(hull_covers _ _).2,(hull_covers _ _).1,(hull_covers _ _).2,
      guaranteed_narrow g.guarantee (hull_min g.plannedValue g.actualValue)
        (hull_min g.plannedLimit g.actualLimit)⟩

theorem no_widening {x : PageCase} {p : Policy} (h : feasible x p = false)
    (I J : Interval) : guarded x I J p = false := by
  apply Bool.eq_false_iff.mpr
  intro k
  exact Bool.false_ne_true (h.symm.trans ((feasible_iff _ _).mpr
    ⟨I,J,(guarded_iff _ _ _ _).mp k⟩))

theorem incorrect_page {x : PageCase} (bad : ¬ Machine.Meaning x.term x.shown)
    (I J : Interval) (p : Policy) : guarded x I J p = false := by
  apply Bool.eq_false_iff.mpr
  exact fun h => bad ((guarded_iff _ _ _ _).mp h).result

/- The expression and pairings below are synthetic. The documents and
   actual receiving observations are generated from retained records. -/
open ExactCases
def document2253 : Receipt := ⟨token2253,input2253,0,product2253,measured2253,decimal2253⟩
def document2254 : Receipt := ⟨token2254,input2254,0,product2254,measured2254,decimal2254⟩
def document2262 : Receipt := ⟨token2262,input2262,0,product2262,measured2262,decimal2262⟩
def document2298 : Receipt := ⟨token2298,input2298,0,product2298,measured2298,decimal2298⟩

def atLimit (doc : Receipt) (limitValue : Int) : PageCase :=
  ⟨.bin .add (.lit 9007199254740992) (.lit 1),2,limitValue,9007199254740993,
    [false,true,false,false,true,true],doc,document2298⟩

def nearCase := atLimit document2253 9007199254740992
def farCase := {atLimit document2253 0 with thresholdDoc := document2262}
def integerCase := atLimit document2254 9007199254740992

theorem conditional_safety :
    audit document2253 = .inexactValue ∧
    feasible farCase .all = true ∧
    feasible nearCase .all = false ∧
    feasible nearCase (.one .ge) = true ∧
    feasible nearCase (.one .gt) = false ∧
    feasible integerCase .all = true := by decide +kernel

theorem cannot_repair_near (I J : Interval) : guarded nearCase I J .all = false :=
  no_widening conditional_safety.2.2.1 I J

theorem passage_away_from_boundary :
    farCase.flags = six (received farCase.resultDoc) (received farCase.thresholdDoc) :=
  (full_transfer (x := farCase) (I := resultHull farCase) (J := limitHull farCase)
    conditional_safety.2.1).2

theorem endpoint_trap :
    let i := hull (integer 1) (integer 3)
    let j := hull (integer 2) (integer 2)
    agrees i.lo j.hi = agrees i.hi j.lo ∧ authorize i j .eq = false := by decide +kernel

example : feasible nearCase (.one .eq) = false := by decide +kernel
example : feasible nearCase (.one .ne) = false := by decide +kernel
example : feasible nearCase (.one .le) = false := by decide +kernel
example : feasible nearCase (.one .lt) = true := by decide +kernel
example : feasible {farCase with flags := []} .all = false := by decide +kernel
example : feasible {farCase with capacity := 1} .all = false := by decide +kernel

end ExactBridge
