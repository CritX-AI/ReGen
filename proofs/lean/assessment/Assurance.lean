import Machine
import Routes
import CodecGrammar
import Exact
import Ledger
import Frames
import TraceOnline
import Commit

/- A release *model*, not a claim that the production implementation was
   verified. Plan authority, log completeness and authenticity are assumptions. -/
namespace Assurance
open Codec
inductive Reading where
  | integer (z : Int)
  | binary (bits : Nat)
  deriving DecidableEq

def readOK (z : Int) : Bool → Reading → Bool
  | false, .integer x => decide (z = x)
  | true, .binary w =>
    let x := Exact.integer z
    let y := Exact.decode w
    decide (w < 18446744073709551616 ∧ Exact.exp w < 2047 ∧
        x.n * (y.d : Int) = y.n * (x.d : Int))
  | _,_ => false

def Preserved (z : Int) : Bool → Reading → Prop
  | false, .integer x => z = x
  | true, .binary w => Exact.valid w ∧
      ∀ t, Exact.cut (Exact.integer z) t = Exact.cut (Exact.decode w) t
  | _,_ => False

theorem read_iff {z mode obs} : readOK z mode obs = true ↔ Preserved z mode obs := by
  cases mode <;> cases obs <;>
    simp [readOK,Preserved,Exact.all_cuts_iff,Exact.same,Exact.valid,and_assoc]

def possible (z : Int) (mode : Bool) :=
  mode = true → ∃ w, Exact.valid w ∧ Exact.same (Exact.integer z) (Exact.decode w)
def supply (z : Int) (mode : Bool) : Reading :=
  if mode then .binary (Exact.encode (Exact.integer z)) else .integer z

theorem realizable_read {z mode} (h : possible z mode) : Preserved z mode (supply z mode) := by
  cases mode with
  | false => rfl
  | true =>
    have p := Exact.fits_encode ((Exact.fits_iff _).mpr (h rfl))
    exact ⟨p.1,(Exact.all_cuts_iff _ _).mpr p.2⟩

theorem necessary_read {z mode obs} (h : Preserved z mode obs) : possible z mode := by
  intro b
  subst mode
  cases obs with
  | integer => contradiction
  | binary w => exact ⟨w,h.1,(Exact.all_cuts_iff _ _).mp h.2⟩

structure Plan where
  term : Machine.Expr
  cut : Int
  stack : Nat
  trace : Trace.Plan
  ledger : Ledger.Plan
  via : List Format
  fee : Nat
  cap : Nat
  credit : Nat
  binary : Bool
  hold : Bool

structure Evidence where
  shown : Int
  flags : List Bool
  receiver : Reading
  candidate : Bytes
  entries : List Ledger.Entry
  frames : List Delivery.Msg
  log : List (List TraceOnline.Msg)
  journal : List Commit.Command
  installed : Commit.Image

def route (p : Plan) := p.via ++ [.toml]
def goal (p : Plan) : Commit.Image := ⟨p.trace.run,p.ledger.bytes⟩
def history (e : Evidence) := TraceOnline.decode e.log.flatten
def flight (p : Plan) (e : Evidence) :=
  TraceOnline.finish (Delivery.pump TraceOnline.step (TraceOnline.boot p.trace) e.log)

def verify (p : Plan) (e : Evidence) : Bool :=
  Machine.page p.stack p.term p.cut e.shown e.flags &&
  readOK e.shown p.binary e.receiver &&
  decide ((Codec.read .json p.trace.source).bind threshold = some e.shown) &&
  decide (Routes.execute p.cap p.fee .json (route p) p.trace.source = some e.candidate) &&
  Ledger.grade p.ledger e.entries e.candidate Ledger.faithful &&
  Frames.check p.credit e.frames e.candidate &&
  flight p e &&
  Commit.accept (goal p) e.journal e.installed &&
  decide (p.ledger.run = p.trace.run ∧ p.ledger.owner = p.trace.scope.issuer ∧ p.hold = false)

/- Independent declarative statement. No mention of machine execution,
   document decoding, weighted scoring, frame folding or the online monitor. -/
structure Basis (p : Plan) (d : Doc) (z : Int) : Prop where
  lex : lexical d = true
  parse : CodecGrammar.Phrase (.first (.object [])) d
  src : p.trace.source = json d
  dst : p.ledger.bytes = toml d
  field : threshold d = some z
  math : Machine.Meaning p.term z
  stack : Machine.space p.term ≤ p.stack
  cost : Routes.cost p.fee d .json (route p) ≤ p.cap
  credit : p.ledger.bytes.length ≤ p.credit
  receivable : possible z p.binary
  population : Trace.Valid p.trace
  parts : p.ledger.parts ≠ [] ∧ (p.ledger.parts.map Ledger.Piece.id).Nodup ∧
          p.ledger.parts.flatMap Ledger.Piece.data = p.ledger.bytes
  run : p.ledger.run = p.trace.run
  issuer : p.ledger.owner = p.trace.scope.issuer
  policy : p.hold = false

structure Realizes (p : Plan) (e : Evidence) : Prop where
  comparison : e.flags = RecoveredNumbers.flags e.shown p.cut
  receiver : Preserved e.shown p.binary e.receiver
  candidate : e.candidate = p.ledger.bytes
  accounted : e.entries = Ledger.copy p.ledger.parts
  wire : Frames.Conforms p.credit e.frames e.candidate
  directed : (Trace.observed (history e).rows).Perm (p.trace.edges.map (Trace.bind p.trace))
  attempts : (history e).events.Perm (Events.run p.trace.items .pass)
  journal : Commit.exec (goal p) e.journal = .released
  installed : e.installed = goal p

variable {p : Plan} {e : Evidence} {d : Doc} {z : Int}

theorem ends_toml (i : Format) (r : List Format) :
    Routes.last i (r ++ [.toml]) = .toml := by
  induction r generalizing i with
  | nil => rfl
  | cons _ _ ih => exact ih _

theorem routed (p : Plan) (b : Bytes) :
    Routes.execute p.cap p.fee .json (route p) p.trace.source = some b ↔
      ∃ d, valid d = true ∧ p.trace.source = json d ∧ b = toml d ∧
          Routes.cost p.fee d .json (route p) ≤ p.cap := by
  rw [Routes.run_iff,route,ends_toml]
  rfl

theorem online (p : Plan) (e : Evidence) : flight p e = Trace.accept p.trace (history e) :=
  TraceOnline.by_chunks p.trace e.log

theorem reflected (p : Plan) (e : Evidence) :
    verify p e = true ↔ (∃ d, Basis p d e.shown) ∧ Realizes p e := by
  simp only [verify,Bool.and_eq_true_iff,decide_eq_true_eq,and_assoc,Machine.page_iff,read_iff,
    routed,Ledger.perfect_iff,Frames.check_iff,online,Trace.accept_iff,Commit.accept]
  constructor
  · rintro ⟨s,m,b,r,v,⟨d,h,q,t,c⟩,a,l,o,w,pop,ed,ex,j,i,u,k,f⟩
    have jread : Codec.read .json p.trace.source = some d := (Codec.read_iff ..).mpr ⟨h,q⟩
    rw [jread,Option.bind_some] at v
    obtain ⟨lex,grammar⟩ := (CodecGrammar.valid_iff d).mp h
    have length := w.1
    rw [o] at length
    exact ⟨⟨d,lex,grammar,q,o.symm.trans t,v,m,s,c,length,necessary_read r,pop,
      of_decide_eq_true a,u,k,f⟩,b,r,o,l,w,ed,ex,j,i⟩
  · rintro ⟨⟨d,a⟩,b⟩
    have h := (CodecGrammar.valid_iff d).mpr ⟨a.lex,a.parse⟩
    have q := (Codec.read_iff .json p.trace.source d).mpr ⟨h,a.src⟩
    refine ⟨a.stack,a.math,b.comparison,b.receiver,?_,⟨d,h,a.src,b.candidate.trans a.dst,a.cost⟩,
      decide_eq_true a.parts,b.accounted,b.candidate,b.wire,a.population,b.directed,b.attempts,
      b.journal,b.installed,a.run,a.issuer,a.policy⟩
    rw [q,Option.bind_some,a.field]

def canonical (p : Plan) (z : Int) : Evidence :=
  ⟨z,RecoveredNumbers.flags z p.cut,supply z p.binary,p.ledger.bytes,Ledger.copy p.ledger.parts,
   Frames.one p.ledger.bytes,[(TraceOnline.due p.trace).map TraceOnline.deliver],
   Commit.recipe (goal p) .released,goal p⟩

theorem canonical_valid (a : Basis p d z) : verify p (canonical p z) = true := by
  have tr : Trace.accept p.trace (history (canonical p z)) = true := by
    unfold history
    simp only [canonical,List.flatten_cons,List.flatten_nil,List.append_nil]
    rw [← TraceOnline.streaming_refinement,TraceOnline.monitor,TraceOnline.exact]
    exact ⟨TraceOnline.due p.trace,by simp [TraceOnline.boot,Trace.planCheck_iff.mpr a.population],
           by rw [TraceOnline.pay_delivery]⟩
  exact (reflected ..).mpr ⟨⟨d,a⟩,rfl,realizable_read a.receivable,rfl,rfl,
    Frames.check_iff.mp (Frames.one_ok a.credit),(Trace.accept_iff.mp tr).2.1,
    (Trace.accept_iff.mp tr).2.2,(of_decide_eq_true (Commit.feasible (goal p))).1,rfl⟩

theorem feasible_iff (p : Plan) :
    (∃ e, verify p e = true) ↔ ∃ d z, Basis p d z := by
  constructor
  · rintro ⟨e,h⟩
    obtain ⟨⟨d,b⟩,_⟩ := (reflected ..).mp h
    exact ⟨d,e.shown,b⟩
  · rintro ⟨d,z,b⟩
    exact ⟨canonical p z,canonical_valid b⟩

theorem agreed (ok : verify p e = true) :
    Codec.agrees p.trace.source e.installed.payload = true := by
  obtain ⟨⟨d,b⟩,r⟩ := (reflected ..).mp ok
  rw [r.installed]
  exact (pair_iff ..).mpr ⟨d,(CodecGrammar.valid_iff d).mpr ⟨b.lex,b.parse⟩,b.src,b.dst⟩

theorem unique_outcome {f : Evidence} (ok : verify p e = true) (other : verify p f = true) :
    e.shown = f.shown ∧ e.flags = f.flags ∧ e.candidate = f.candidate ∧
    e.installed = f.installed ∧ e.entries = f.entries := by
  obtain ⟨⟨_,a⟩,b⟩ := (reflected ..).mp ok
  obtain ⟨⟨_,x⟩,y⟩ := (reflected ..).mp other
  have v := Machine.deterministic a.math x.math
  exact ⟨v,by rw [b.comparison,y.comparison,v],b.candidate.trans y.candidate.symm,
         b.installed.trans y.installed.symm,b.accounted.trans y.accounted.symm⟩

theorem covered (ok : verify p e = true) {r : Nat} (hr : r ∈ p.trace.approved) :
    ∃ x ∈ p.trace.edges, x.target = r ∧
      Trace.Row.recorded (Trace.bind p.trace x) ∈ (history e).rows ∧
      ((Trace.observed (history e).rows).map (fun o => o.edge.serial)).count x.serial = 1 ∧
      Events.Event.finish x.test .pass ∈ (history e).events ∧
      ((history e).events.map Events.project).count (.finish x.test) = 1 := by
  obtain ⟨⟨_,a⟩,b⟩ := (reflected ..).mp ok
  exact Trace.coverage (Trace.accept_iff.mpr ⟨a.population,b.directed,b.attempts⟩) hr

theorem durable (ok : verify p e = true) (old : Commit.Image) :
    Commit.read old (goal p) (Commit.recover (Commit.exec (goal p) e.journal)) = e.installed ∧
    (Commit.recipe (goal p) .released).Sublist e.journal := by
  have b := ((reflected ..).mp ok).2
  have h : Commit.accept (goal p) e.journal e.installed = true :=
    decide_eq_true (And.intro b.journal b.installed)
  exact ⟨(Commit.read_after_ack h old).2.2.trans b.installed.symm,Commit.ordered h⟩

theorem hold_blocks (blocked : p.hold = true) : verify p e = false := by
  cases h : verify p e with
  | false => rfl
  | true =>
    obtain ⟨⟨_,a⟩,_⟩ := (reflected ..).mp h
    exact False.elim (Bool.false_ne_true (a.policy.symm.trans blocked))

theorem wrong_source (v : valid d = true) (s : p.trace.source = json d)
    (field : threshold d = some z) (wrong : ¬ Machine.Meaning p.term z) :
    verify p e = false := by
  cases h : verify p e with
  | false => rfl
  | true =>
    obtain ⟨⟨d',a⟩,_⟩ := (reflected ..).mp h
    have same := json_inj v ((CodecGrammar.valid_iff d').mpr ⟨a.lex,a.parse⟩) (s.symm.trans a.src)
    subst d'
    have hz := Option.some.inj (field.symm.trans a.field)
    exact False.elim (wrong (hz.symm ▸ a.math))

end Assurance
