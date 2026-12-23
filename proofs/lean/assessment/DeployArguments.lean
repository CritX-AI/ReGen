import DeployWire
/- Exact text boundary for the proposed Quadlet review artifact.
   These are structural delimiter checks, not the complete lexical,
   public-data or service-generator checks of the operational adapter. -/
namespace DeployArguments
open Deploy DeployWire

def joined : Launch := { reviewer with argv := ["a b"] }
def splitArg : Launch := { reviewer with argv := ["a","b"] }

theorem weak_shape_wire_collision :
    shape joined = true ∧ shape splitArg = true ∧ joined ≠ splitArg ∧
    artifact (emit .quadlet joined) = artifact (emit .quadlet splitArg) := by decide +kernel

theorem typed_reflexive :
    convert only .pod (emit .pod reviewer) = some (emit .pod reviewer) := by decide +kernel

def directed (p : Permit) (t : Platform) (s : Config) :=
  if platform s = t then none else convert p t s

theorem directed_iff {p t s c} :
    directed p t s = some c ↔ platform s ≠ t ∧ convert p t s = some c := by
  by_cases e : platform s = t <;> simp [directed,e]

theorem directed_identity_refusal (p : Permit) (s : Config) :
    directed p (platform s) s = none := by simp [directed]

theorem directed_back {p t s c} (ok : directed p t s = some c) :
    directed p (platform s) c = some s := by
  obtain ⟨ne,g⟩ := directed_iff.mp ok
  exact directed_iff.mpr ⟨by rw [(same_launch g).1]; exact Ne.symm ne,round_trip g⟩

def fields (c : Char) (s : String) : List String :=
  (s.toList.splitOn c).map String.ofList

theorem fields_join (c : Char) (xs : List String)
    (nonempty : xs ≠ []) (clean : ∀ s ∈ xs, c ∉ s.toList) :
    fields c (String.intercalate (String.singleton c) xs) = xs := by
  have g : ∀ l ∈ xs.map String.toList, c ∉ l := by
    intro l hl
    obtain ⟨s,h,rfl⟩ := List.mem_map.mp hl
    exact clean s h
  rw [fields,String.toList_intercalate,String.toList_singleton,
    List.splitOn_intercalate c g (by simpa using nonempty)]
  simp [Function.comp_def]

theorem fields_rebuild (c : Char) (s : String) :
    String.intercalate (String.singleton c) (fields c s) = s := by
  apply String.toList_inj.mp
  simp [fields,Function.comp_def]

theorem join_injective {c : Char} {xs ys : List String}
    (nx : xs ≠ []) (ny : ys ≠ [])
    (hx : ∀ s ∈ xs, c ∉ s.toList) (hy : ∀ s ∈ ys, c ∉ s.toList)
    (e : String.intercalate (String.singleton c) xs =
         String.intercalate (String.singleton c) ys) : xs = ys := by
  have h := congrArg (fields c) e
  rw [fields_join c xs nx hx,fields_join c ys ny hy] at h
  exact h

def word (s : String) := decide (s ≠ "" ∧ ' ' ∉ s.toList ∧
  '\r' ∉ s.toList ∧ '\n' ∉ s.toList)

def wordsOK (xs : List String) := decide (xs ≠ []) && xs.all word
def exec (xs : List String) := String.intercalate " " xs
def readExec (s : String) : Option (List String) :=
  let xs := fields ' ' s
  if wordsOK xs then some xs else none

theorem words_iff (xs : List String) : wordsOK xs = true ↔
    xs ≠ [] ∧ ∀ s ∈ xs, s ≠ "" ∧ ' ' ∉ s.toList ∧ '\r' ∉ s.toList ∧ '\n' ∉ s.toList := by
  simp only [wordsOK,word,Bool.and_eq_true,decide_eq_true_eq,List.all_eq_true]

theorem exec_fields {xs : List String} (ok : wordsOK xs = true) :
    fields ' ' (exec xs) = xs := by
  obtain ⟨ne,h⟩ := (words_iff _).mp ok
  exact fields_join ' ' xs ne (fun s g => (h s g).2.1)

theorem exec_roundtrip {xs : List String} (ok : wordsOK xs = true) :
    readExec (String.intercalate " " xs) = some xs := by
  change readExec (exec xs) = some xs
  simp only [readExec,exec_fields ok,ok,if_true]

theorem exec_iff (s : String) (xs : List String) :
    readExec s = some xs ↔ wordsOK xs = true ∧ String.intercalate " " xs = s := by
  constructor
  · simp only [readExec]
    split
    · rename_i h
      intro e
      cases Option.some.inj e
      exact ⟨h,fields_rebuild ' ' s⟩
    · intro e; contradiction
  · rintro ⟨ok,rfl⟩
    exact exec_roundtrip ok

theorem exec_injective {xs ys : List String} (x : wordsOK xs = true)
    (y : wordsOK ys = true) (h : String.intercalate " " xs = String.intercalate " " ys) :
    xs = ys := by
  have e := congrArg readExec h
  rw [exec_roundtrip x,exec_roundtrip y] at e
  exact Option.some.inj e

theorem exec_reject (s : String) : readExec s = none ↔
    ¬ ∃ xs, wordsOK xs = true ∧ String.intercalate " " xs = s := by
  simp only [← exec_iff]
  cases readExec s <;> simp

theorem literal_distinction :
    wordsOK joined.argv = false ∧ wordsOK splitArg.argv = true ∧
    readExec (exec joined.argv) = some splitArg.argv := by decide +kernel

theorem no_lf_exec {xs : List String} (ok : wordsOK xs = true) :
    '\n' ∉ (exec xs).toList := by
  have h := (words_iff _).mp ok
  unfold exec
  induction xs with
  | nil => simp
  | cons a xs ih =>
    have aa := (h.2 a (by simp)).2.2.2
    cases xs with
    | nil => simpa
    | cons b ys =>
      have k := ih (by simp [wordsOK] at ok ⊢; exact ok.2)
        ⟨by simp,fun x mem => h.2 x (List.mem_cons_of_mem _ mem)⟩
      simp only [String.intercalate_cons_cons,String.toList_append,List.mem_append]
      have sp : '\n' ∉ " ".toList := by decide
      exact fun q => q.elim (fun p => p.elim aa sp) k

/- Complete review text. Header values are recovered by positions and
   the final test insists on exact reconstruction of every literal byte.
   Environment occurrences retain their order and the enclosing shape
   forbids duplicate names. -/
def noBreak (s : String) := decide ('\n' ∉ s.toList ∧ '\r' ∉ s.toList)
def bindingOK (v : String × String) :=
  word v.1 && word v.2 && decide ('=' ∉ v.1.toList ∧ '=' ∉ v.2.toList)
def framed (w : Launch) :=
  shape w && noBreak w.logical && noBreak w.image &&
    wordsOK w.argv && w.env.all bindingOK

def binding (v : String × String) := "Environment=" ++ v.1 ++ "=" ++ v.2
def layout (w : Launch) := "[Container]" :: ("Image=" ++ w.image) ::
  ("Label=io.critx.workload=" ++ w.logical) :: ("Exec=" ++ exec w.argv) ::
  (w.env.map binding ++ [""])

def suffix (start s : String) := String.ofList (s.toList.drop start.toList.length)

def readPair (s : String) : String × String :=
  match fields '=' s with
  | [_,a,b] => (a,b)
  | _ => ("","")

def candidate (s : String) : Launch :=
  match fields '\n' s with
  | _::image::label::line::rows =>
    ⟨suffix "Label=io.critx.workload=" label,suffix "Image=" image,
     fields ' ' (suffix "Exec=" line),rows.dropLast.map readPair⟩
  | _ => ⟨"","",[],[]⟩

def parse (s : String) : Option Launch :=
  let w := candidate s
  if framed w && decide (render .quadlet w = s) then some w else none

theorem suffix_left (start s : String) : suffix start (start ++ s) = s := by
  rw [suffix,String.toList_append,List.drop_left,String.ofList_toList]

theorem binding_inverse {v : String × String} (h : bindingOK v = true) :
    readPair (binding v) = v := by
  simp only [bindingOK,Bool.and_eq_true,decide_eq_true_eq] at h
  have spell : binding v = String.intercalate (String.singleton '=') ["Environment",v.1,v.2] := by
    simp [binding,String.append_assoc,show String.singleton '=' = "=" from rfl]
  have no : ∀ x ∈ ["Environment",v.1,v.2], '=' ∉ x.toList := by
    intro x g
    simp only [List.mem_cons,List.not_mem_nil,or_false] at g
    rcases g with rfl|rfl|rfl
    · decide
    · exact h.2.1
    · exact h.2.2
  rw [readPair,spell,fields_join _ _ (by simp) no]

theorem env_layout (env : List (String × String)) :
    String.intercalate "\n" (env.map binding ++ [""]) = String.join (env.map unitEnv) := by
  induction env with
  | nil => simp
  | cons a xs ih =>
    rw [List.map_cons,List.cons_append,String.intercalate_cons_of_ne_nil (by simp),ih,
        List.map_cons,String.join_cons]
    rfl

theorem expanded (w : Launch) : String.intercalate "\n" (layout w) =
    "[Container]" ++ "\n" ++ (("Image=" ++ w.image) ++ "\n" ++
      (("Label=io.critx.workload=" ++ w.logical) ++ "\n" ++ (("Exec=" ++ exec w.argv)
      ++ "\n" ++ String.join (w.env.map unitEnv)))) := by
  simp only [layout,String.intercalate_cons_cons,
    String.intercalate_cons_of_ne_nil (l := w.env.map binding ++ [""]) (by simp),env_layout]

theorem rearrange (a b c d p q r s f x y z : String)
    (u : x = p ++ f ++ q) (v : y = f ++ r) (w : z = f ++ s) :
    x ++ a ++ y ++ b ++ z ++ c ++ f ++ d =
    p ++ f ++ ((q ++ a) ++ f ++ ((r ++ b) ++ f ++ ((s ++ c) ++ f ++ d))) := by
  simp only [u,v,w,String.append_assoc]

theorem organized (a b c d : String) :
    "[Container]\nImage=" ++ a ++ "\nLabel=io.critx.workload=" ++ b ++
    "\nExec=" ++ c ++ "\n" ++ d =
    "[Container]" ++ "\n" ++ (("Image=" ++ a) ++ "\n" ++
      (("Label=io.critx.workload=" ++ b) ++ "\n" ++ (("Exec=" ++ c)
      ++ "\n" ++ d))) := by
  exact rearrange a b c d "[Container]" "Image=" "Label=io.critx.workload=" "Exec=" "\n"
    "[Container]\nImage=" "\nLabel=io.critx.workload=" "\nExec="
    (by decide +kernel) (by decide +kernel) (by decide +kernel)

theorem serializer (w : Launch) :
    render .quadlet w = String.intercalate "\n" (layout w) :=
  Eq.trans (organized w.image w.logical (exec w.argv) (String.join (w.env.map unitEnv))) (expanded w).symm

theorem clean_lines {w} (h : framed w = true) :
    ∀ s ∈ layout w, '\n' ∉ s.toList := by
  simp only [framed,noBreak,Bool.and_eq_true,decide_eq_true_eq,List.all_eq_true] at h
  intro s hs
  simp only [layout,List.mem_cons,List.mem_append,List.mem_map,List.not_mem_nil,or_false] at hs
  rcases hs with rfl | rfl | rfl | rfl | ⟨p,hp,rfl⟩ | rfl
  · decide
  · rw [String.toList_append,List.mem_append]
    exact fun u => u.elim (by decide) h.1.1.2.1
  · rw [String.toList_append,List.mem_append]
    exact fun u => u.elim (by decide) h.1.1.1.2.1
  · rw [String.toList_append,List.mem_append]
    exact fun u => u.elim (by decide) (no_lf_exec h.1.2)
  · have v := h.2 p hp
    simp only [bindingOK,word,Bool.and_eq_true,decide_eq_true_eq] at v
    simp only [binding,String.toList_append,List.mem_append]
    exact fun u => u.elim (fun q => q.elim (fun t => t.elim (by decide) v.1.1.2.2.2)
      (by decide)) v.1.2.2.2.2
  · decide

theorem restore {w} (h : framed w = true) : candidate (render .quadlet w) = w := by
  have l : fields '\n' (render .quadlet w) = layout w := by
    rw [serializer]
    exact fields_join '\n' _ (by simp [layout]) (clean_lines h)
  simp only [framed,Bool.and_eq_true,List.all_eq_true] at h
  have env : (w.env.map binding).map readPair = w.env := by
    rw [List.map_map]
    exact (List.map_congr_left (g := id) (fun v hv => binding_inverse (h.2 v hv))).trans
      (List.map_id _)
  simp only [candidate,l,layout,suffix_left,exec_fields h.1.2,List.dropLast_concat,env]

theorem parse_iff (s : String) (w : Launch) :
    parse s = some w ↔ framed w = true ∧ render .quadlet w = s := by
  constructor
  · simp only [parse,Bool.and_eq_true,decide_eq_true_eq]
    split
    · rename_i h
      intro e
      cases Option.some.inj e
      exact h
    · intro e; contradiction
  · rintro ⟨ok,rfl⟩
    simp [parse,restore ok,ok]

theorem render_injective {w v} (h : framed w = true) (g : framed v = true)
    (e : render .quadlet w = render .quadlet v) : w = v := by
  have k := congrArg candidate e
  rw [restore h,restore g] at k
  exact k

theorem parse_reject (s : String) : parse s = none ↔
    ¬ ∃ w, framed w = true ∧ render .quadlet w = s := by
  simp only [← parse_iff]
  cases parse s <;> simp

theorem parse_fixture : parse (file .quadlet) = some reviewer := by
  apply (parse_iff _ _).mpr
  exact ⟨by decide +kernel,by decide +kernel⟩

theorem directed_readback {p s c w}
    (ok : directed p .quadlet s = some c)
    (src : project s = some w) (h : framed w = true) :
    (artifact c).bind parse = some w := by
  have eq := (image_iff (directed_iff.mp ok).2 (render .quadlet w)).mpr ⟨w,src,rfl⟩
  rw [eq,Option.bind_some]
  exact (parse_iff _ _).mpr ⟨h,rfl⟩

end DeployArguments
