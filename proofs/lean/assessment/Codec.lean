import Std
/- Canonical JSON objects and TOML documents. Punctuation delimiters, ordered
   fields, array members, inline objects and scalar lexemes are retained.
   No backend parser is imported. Raw wire words have type List Nat. -/
namespace Codec
abbrev Bytes := List Nat
inductive Tok where
  | text (s : Bytes)
  | atom (head : Nat) (tail : Bytes)
  | assign | sep | arr | obj | endA | endO
  deriving DecidableEq, Repr
abbrev Doc := List Tok

inductive Format where
  | json | toml
  deriving DecidableEq, Repr

def digit (b : Nat) := decide (48 ≤ b ∧ b ≤ 57)
def bare (b : Nat) := digit b || [45,97,101,102,108,114,115,116,117].contains b
def simple (b : Nat) := decide (32 ≤ b ∧ b ≤ 126 ∧ b ≠ 34 ∧ b ≠ 92)

def change (depth : Nat) : Tok → Nat
 | .arr | .obj => depth+1
 | .endA | .endO => depth-1
 | _ => depth

def emit (f : Format) (depth : Nat) : Tok → Bytes
 | .text s => 34 :: (s ++ [34])
 | .atom a s => a :: s
 | .assign => if f = .json then [58,32] else [32,61,32]
 | .sep => if f = .toml ∧ depth = 0 then [10] else [44,32]
 | .arr => [91]
 | .obj => [123]
 | .endA => [93]
 | .endO => [125]

def wire (f : Format) (depth : Nat) : Doc → Bytes
 | [] => []
 | t::ts => emit f depth t ++ wire f (change depth t) ts

def json (d : Doc) : Bytes := 123 :: (wire .json 0 d ++ [125])
def toml (d : Doc) : Bytes := wire .toml 0 d ++ [10]

def clean : Tok → Bool
 | .text s => s.all simple
 | .atom a s => bare a && s.all bare
 | _ => true

def startsAtom : Doc → Bool
 | .atom .. :: _ => true
 | _ => false

def separate : Tok → Doc → Bool
 | .atom ..,ts => !startsAtom ts
 | _,_ => true

def lexical : Doc → Bool
 | [] => true
 | t::ts => clean t && separate t ts && lexical ts

def nonbare : Bytes → Bool
 | [] => true
 | x::_ => !bare x

def peel : Bytes → Option (Tok × Bytes)
 | [] => none
 | b::s =>
   if bare b then some (.atom b (s.takeWhile bare),s.dropWhile bare)
   else match b with
   | 34 => some (.text (s.takeWhile simple),(s.dropWhile simple).tail)
   | 58 => some (.assign,s.tail)
   | 32 => some (.assign,s.tail.tail)
   | 44 => some (.sep,s.tail)
   | 10 => some (.sep,s)
   | 91 => some (.arr,s)
   | 93 => some (.endA,s)
   | 123 => some (.obj,s)
   | 125 => some (.endO,s)
   | _ => none

def scan : Nat → Bytes → Option Doc
 | _, [] => some []
 | 0, _::_ => none
 | n+1, b::bs => do
    let (t,r) ← peel (b::bs)
    return t :: (← scan n r)

theorem split_prefix {p : Nat → Bool} {s : Bytes} (h : s.all p = true)
    (r : Bytes) (stop : r.takeWhile p = [] ∧ r.dropWhile p = r) :
    (s ++ r).takeWhile p = s ∧ (s ++ r).dropWhile p = r := by
  induction s with
  | nil => exact stop
  | cons a xs ih =>
    rw [List.all_cons,Bool.and_eq_true] at h
    simp [h.1,(ih h.2).1,(ih h.2).2]

theorem text_boundary {s : Bytes} (h : s.all simple = true) (r : Bytes) :
    (s ++ 34::r).takeWhile simple = s ∧ (s ++ 34::r).dropWhile simple = 34::r :=
  split_prefix h _ ⟨rfl,rfl⟩

theorem atom_boundary {s r : Bytes} (h : s.all bare = true) (g : nonbare r = true) :
    (s ++ r).takeWhile bare = s ∧ (s ++ r).dropWhile bare = r := by
  apply split_prefix h
  cases r with
  | nil => exact ⟨rfl,rfl⟩
  | cons a xs =>
    simp [nonbare] at g
    simp [g]

theorem emit_positive (f : Format) (k : Nat) (t : Tok) : 0 < (emit f k t).length := by
  cases t <;> simp only [emit] <;> first | simp | (split <;> simp)

theorem wire_bound (f : Format) (k : Nat) (d : Doc) : d.length ≤ (wire f k d).length := by
  induction d generalizing k with
  | nil => simp
  | cons a xs ih =>
    have := emit_positive f k a
    have := ih (change k a)
    simp only [wire,List.length_append,List.length_cons]
    omega

theorem nonbare_wire (f : Format) (k : Nat) (d : Doc) (h : startsAtom d = false) :
    nonbare (wire f k d) = true := by
  cases d with
  | nil => rfl
  | cons t ts =>
    cases t <;> simp only [wire,emit] <;> first | rfl | (split <;> rfl) | contradiction

theorem peel_emit (f : Format) (k : Nat) (t : Tok) (ts : Doc)
    (h : clean t = true) (g : separate t ts = true) :
    peel (emit f k t ++ wire f (change k t) ts) = some (t,wire f (change k t) ts) := by
  cases t with
  | text s =>
    let r := wire f (change k (.text s)) ts
    change peel ((34 :: (s ++ [34])) ++ r) = _
    rw [List.cons_append,List.append_assoc,List.singleton_append]
    change some (Tok.text ((s ++ 34::r).takeWhile simple),((s ++ 34::r).dropWhile simple).tail) = _
    rw [(text_boundary h r).1,(text_boundary h r).2]
    rfl
  | atom a s =>
    simp only [clean,Bool.and_eq_true] at h
    simp only [separate,Bool.not_eq_true'] at g
    have cut := atom_boundary h.2 (nonbare_wire f (change k (.atom a s)) ts g)
    simp only [emit,List.cons_append,peel, h.1, if_true,cut.1,cut.2]
  | assign | sep => simp only [emit]; split <;> rfl
  | arr | obj | endA | endO => rfl

theorem scan_wire (f : Format) (k n : Nat) (d : Doc) (h : lexical d = true)
    (fuel : d.length ≤ n) : scan n (wire f k d) = some d := by
  induction d generalizing k n with
  | nil => simp [wire,scan]
  | cons t ts ih =>
    simp only [lexical,Bool.and_eq_true] at h
    cases n with
    | zero => simp at fuel
    | succ n =>
      have p := peel_emit f k t ts h.1.1 h.1.2
      have tail := ih (change k t) n h.2 (by simpa using fuel)
      rw [wire]
      generalize emit f k t ++ wire f (change k t) ts = word at p ⊢
      cases word with
      | nil => contradiction
      | cons => simp [scan,p,tail]

def raw (b : Bytes) := scan b.length b

theorem raw_wire (f : Format) (k : Nat) (d : Doc) (h : lexical d = true) :
    raw (wire f k d) = some d := scan_wire f k _ d h (wire_bound _ _ _)

def frame (f : Format) (d : Doc) := match f with
 | .json => json d
 | .toml => toml d

def unframe (f : Format) (b : Bytes) := match f with
 | .json => b.tail.dropLast
 | .toml => b.dropLast

theorem unframe_frame (f : Format) (d : Doc) : unframe f (frame f d) = wire f 0 d := by
  cases f <;> simp [frame,unframe,json,toml]


/- Decimal interpretation is the ordinary base-ten fold, restricted to i64.
   Zero has exactly one spelling. The sign is never admitted on its own. -/
def digits (xs : Bytes) := xs.foldl (fun n b => n * 10 + (b-48)) 0
def unsigned : Bytes → Bool
 | [] => false
 | a::xs => digit a && (a != 48 || xs.isEmpty) && xs.all digit

def numeral : Bytes → Option Int
 | [] => none
 | 45::xs =>
   if unsigned xs && 0 < digits xs && digits xs ≤ 9223372036854775808 then
     some (-(digits xs : Int)) else none
 | a::xs =>
   if unsigned (a::xs) && digits (a::xs) ≤ 9223372036854775807 then
     some ((digits (a::xs) : Int)) else none

def scalar (xs : Bytes) := xs == [116,114,117,101] || xs == [102,97,108,115,101] ||
  (numeral xs).isSome

theorem numeral_bounds {xs : Bytes} {n : Int} (h : numeral xs = some n) :
    -9223372036854775808 ≤ n ∧ n ≤ 9223372036854775807 := by
  unfold numeral at h
  split at h
  · contradiction
  · split at h
    · simp_all only [Bool.and_eq_true,decide_eq_true_eq,Option.some.injEq]
      subst n
      omega
    · contradiction
  · split at h
    · simp_all only [Bool.and_eq_true,decide_eq_true_eq,Option.some.injEq]
      subst n
      omega
    · contradiction

/- Each object has its own duplicate-key history. Inner containers suspend
   their parent at the exact continuation expected on closure. -/
inductive Container where
 | array
 | object (keys : List Bytes)
 deriving DecidableEq, Repr
inductive Goal where
 | first (c : Container)
 | next (c : Container)
 | assign (c : Container)
 | value (c : Container)
 | done (c : Container)
 deriving DecidableEq, Repr
abbrev Stack := List Goal

def valueStep (c : Container) (rest : Stack) : Tok → Option Stack
 | .text _ => some (.done c :: rest)
 | .atom a s => if scalar (a::s) then some (.done c :: rest) else none
 | .arr => some (.first .array :: .done c :: rest)
 | .obj => some (.first (.object []) :: .done c :: rest)
 | _ => none

def memberStep (c : Container) (rest : Stack) (t : Tok) : Option Stack :=
 match c,t with
 | .array,t => valueStep .array rest t
 | .object ks,.text x => if x ∈ ks then none else some (.assign (.object (x :: ks)) :: rest)
 | _,_ => none

def closes : Container → Tok → Bool
 | .array,.endA | .object _,.endO => true
 | _,_ => false

def step : Stack → Tok → Option Stack
 | [],_ => none
 | .first c :: rest,t => if closes c t then some rest else memberStep c rest t
 | .next c :: rest,t => memberStep c rest t
 | .assign c :: rest,.assign => some (.value c :: rest)
 | .value c :: rest,t => valueStep c rest t
 | .done c :: rest,.sep => some (.next c :: rest)
 | .done c :: rest,t => if closes c t then some rest else none
 | _,_ => none

def initial : Stack := [.first (.object [])]
def accepting : Stack → Bool
 | [.first (.object [])] | [.done (.object _)] => true
 | _ => false

def run (s : Stack) : Doc → Option Stack
 | [] => some s
 | t::ts => (step s t).bind fun u => run u ts

def grammar (d : Doc) : Bool := (run initial d).any accepting
def valid (d : Doc) := lexical d && grammar d

/- The decoder never treats recognition by the lexer alone as success. The
   byte-for-byte reconstruction test checks every delimiter and whitespace. -/
def read (f : Format) (b : Bytes) : Option Doc := do
 let d ← raw (unframe f b)
 if valid d && frame f d == b then some d else none

def agrees (s t : Bytes) : Bool :=
 match read .json s, read .toml t with
 | some a,some b => decide (a = b)
 | _,_ => false

def transcode (i o : Format) (s : Bytes) := (read i s).map (frame o)

theorem read_frame (f : Format) (d : Doc) (h : valid d = true) :
    read f (frame f d) = some d := by
  have g : lexical d = true := (Bool.and_eq_true _ _).mp h |>.1
  simp [read,unframe_frame,raw_wire f 0 d g,h]

theorem read_iff (f : Format) (b : Bytes) (d : Doc) :
    read f b = some d ↔ valid d = true ∧ b = frame f d := by
  constructor
  · unfold read
    cases ex : raw (unframe f b) with
    | none => simp
    | some c =>
      change (if valid c && frame f c == b then some c else none) = some d → _
      split
      · rename_i h
        simp only [Bool.and_eq_true,beq_iff_eq] at h
        rintro ⟨⟩
        exact ⟨h.1,h.2.symm⟩
      · simp
  · rintro ⟨h,rfl⟩
    exact read_frame _ _ h

theorem refused_iff (f : Format) (b : Bytes) :
    read f b = none ↔ ¬ ∃ d : Doc, valid d = true ∧ b = frame f d := by
  simp only [← read_iff]
  cases read f b <;> simp

theorem frame_inj (f : Format) {x y : Doc} (hx : valid x = true) (hy : valid y = true)
    (h : frame f x = frame f y) : x = y := by
  apply Option.some.inj
  rw [← read_frame f x hx,h,read_frame f y hy]

theorem json_inj {x y : Doc} (hx : valid x = true) (hy : valid y = true)
    (h : json x = json y) : x = y := frame_inj .json hx hy h

theorem toml_inj {x y : Doc} (hx : valid x = true) (hy : valid y = true)
    (h : toml x = toml y) : x = y := frame_inj .toml hx hy h

theorem pair_iff (s t : Bytes) :
    agrees s t = true ↔ ∃ d : Doc, valid d = true ∧ s = json d ∧ t = toml d := by
  constructor
  · unfold agrees
    cases xs : read .json s <;> cases ys : read .toml t <;> simp only [reduceCtorEq, decide_eq_true_eq]
    case some.some d e =>
      rintro rfl
      have l := (read_iff _ _ _).mp xs
      exact ⟨d,l.1,l.2,((read_iff _ _ _).mp ys).2⟩
    all_goals exact False.elim
  · rintro ⟨d,h,rfl,rfl⟩
    have j : read .json (json d) = some d := read_frame .json _ h
    have t : read .toml (toml d) = some d := read_frame .toml _ h
    simp [agrees,j,t]

theorem functional {s a b : Bytes} (h : agrees s a = true) (g : agrees s b = true) :
    a = b := by
  obtain ⟨x,hx,rfl,rfl⟩ := (pair_iff _ _).mp h
  obtain ⟨y,hy,e,rfl⟩ := (pair_iff _ _).mp g
  exact congrArg toml (json_inj hx hy e)

theorem backward_unique {a b t : Bytes} (h : agrees a t = true) (g : agrees b t = true) :
    a = b := by
  obtain ⟨x,hx,rfl,rfl⟩ := (pair_iff _ _).mp h
  obtain ⟨y,hy,rfl,e⟩ := (pair_iff _ _).mp g
  exact congrArg json (toml_inj hx hy e)

theorem pair_exact {x y : Doc} (hx : valid x = true) (hy : valid y = true) :
    agrees (json x) (toml y) = true ↔ x = y := by
  constructor
  · intro h
    have g := (pair_iff (json x) (toml x)).mpr ⟨x,hx,rfl,rfl⟩
    exact toml_inj hx hy (functional g h)
  · rintro rfl
    exact (pair_iff _ _).mpr ⟨x,hx,rfl,rfl⟩

theorem transcode_iff (i o : Format) (s t : Bytes) :
    transcode i o s = some t ↔ ∃ d, valid d = true ∧ s = frame i d ∧ t = frame o d := by
  simp only [transcode,Option.map_eq_some_iff,read_iff]
  constructor
  · rintro ⟨d,⟨h,x⟩,y⟩
    exact ⟨d,h,x,y.symm⟩
  · rintro ⟨d,h,x,y⟩
    exact ⟨d,⟨h,x⟩,y.symm⟩

theorem inverse {i o : Format} {s t : Bytes} (h : transcode i o s = some t) :
    transcode o i t = some s := by
  obtain ⟨d,g,rfl,rfl⟩ := (transcode_iff _ _ _ _).mp h
  exact (transcode_iff _ _ _ _).mpr ⟨d,g,rfl,rfl⟩

theorem compose {i o k : Format} {s t u : Bytes} (h : transcode i o s = some t)
    (g : transcode o k t = some u) : transcode i k s = some u := by
  obtain ⟨d,hd,rfl,rfl⟩ := (transcode_iff _ _ _ _).mp h
  obtain ⟨e,he,x,rfl⟩ := (transcode_iff _ _ _ _).mp g
  cases frame_inj o hd he x
  exact (transcode_iff _ _ _ _).mpr ⟨d,hd,rfl,rfl⟩

theorem byte_attack {s t u : Bytes} (h : agrees s t = true) (changeBytes : u ≠ t) :
    agrees s u = false := by
  cases g : agrees s u with
  | false => rfl
  | true => exact False.elim (changeBytes (functional g h))


def name : Bytes := [116,104,114,101,115,104,111,108,100]

def lookup (key : Bytes) (depth : Nat) : Doc → Option Int
 | [] => none
 | t::ts =>
   match t with
   | .text k =>
     if depth = 0 ∧ k = key then
       match ts with
       | .assign :: .atom a s :: _ => numeral (a::s)
       | _ => lookup key depth ts
     else lookup key depth ts
   | _ => lookup key (change depth t) ts

def threshold (d : Doc) : Option Int := lookup name 0 d

theorem lookup_range (key : Bytes) (depth : Nat) (d : Doc) (n : Int)
    (h : lookup key depth d = some n) :
    -9223372036854775808 ≤ n ∧ n ≤ 9223372036854775807 := by
  induction d generalizing depth with
  | nil => contradiction
  | cons a xs ih =>
    cases a <;> simp only [lookup] at h
    case text k =>
      split at h
      · split at h
        · exact numeral_bounds h
        · exact ih _ h
      · exact ih _ h
    all_goals exact ih _ h

theorem threshold_range {d : Doc} {n : Int} (h : threshold d = some n) :
    -9223372036854775808 ≤ n ∧ n ≤ 9223372036854775807 := lookup_range _ _ _ _ h

theorem lookup_first (key : Bytes) (a : Nat) (s : Bytes) (rest : Doc) :
    lookup key 0 (.text key :: .assign :: .atom a s :: rest) = numeral (a::s) := by
  simp [lookup]

theorem observe {V : Type} (q : Doc → V) {s t : Bytes} (h : agrees s t = true) :
    (read .json s).map q = (read .toml t).map q := by
  obtain ⟨d,hv,rfl,rfl⟩ := (pair_iff _ _).mp h
  have sj : read .json (json d) = some d := read_frame .json _ hv
  have tt : read .toml (toml d) = some d := read_frame .toml _ hv
  rw [sj,tt]

def examplePlan (b : Nat) : Doc :=
 [.text [114,101,113,117,105,114,101,109,101,110,116],.assign,.arr,
  .text [76,97,98],.sep,.text [55],.sep,.text [82,49,55],.endA,.sep,
  .text [116,101,115,116],.assign,.arr,.text [76,97,98],.sep,.text [55],.sep,
  .text [84,51],.endA,.sep,.text [115,99,111,112,101],.assign,.text [65],.sep,
  .text name,.assign,.atom b []]

def sample := examplePlan 49
def rounded := examplePlan 48

theorem valid_sample : valid sample = true := by decide +kernel
theorem threshold_sample : threshold sample = some 1 := by decide +kernel
theorem agrees_sample : agrees (json sample) (toml sample) = true :=
  (pair_iff _ _).mpr ⟨sample,valid_sample,rfl,rfl⟩
theorem valid_rounded : valid rounded = true := by decide +kernel
theorem threshold_rounded : threshold rounded = some 0 := by decide +kernel
theorem agrees_rounded : agrees (json rounded) (toml rounded) = true :=
  (pair_iff _ _).mpr ⟨rounded,valid_rounded,rfl,rfl⟩
theorem sample_swap : agrees (json sample) (toml rounded) ≠ true := by
  intro h
  have e := (pair_exact valid_sample valid_rounded).mp h
  have v := threshold_sample
  rw [e,threshold_rounded] at v
  contradiction

end Codec
