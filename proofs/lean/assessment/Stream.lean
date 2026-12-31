import Delivery
/- A strict line profile that admits printable ASCII and LF only. LF ends
   every record, including an empty one. The first rejected offset is absolute. -/
namespace Stream
abbrev Bytes := List Nat
def data (b : Nat) : Prop := 32 ≤ b ∧ b < 127
def legal (b : Nat) : Prop := b = 10 ∨ data b
def rowsOK (rs : List Bytes) := ∀ r ∈ rs, ∀ b ∈ r, data b
def encode (rs : List Bytes) := rs.flatMap (fun r => r ++ [10])

inductive State where
  | live (offset : Nat) (rows : List Bytes) (tail : Bytes)
  | error (offset : Nat)
  deriving DecidableEq, Repr
def feed : State → Nat → State
  | .error n,_ => .error n
  | .live i rs t,b =>
      if b = 10 then .live (i+1) (rs++[t]) []
      else if 32 ≤ b ∧ b < 127 then .live (i+1) rs (t++[b])
      else .error i

def start := State.live 0 [] []
def parse (xs : Bytes) := xs.foldl feed start
def finish : State → Except Nat (List Bytes)
  | .live i rs t => if t = [] then .ok rs else .error i
  | .error i => .error i
def examine (cs : List Bytes) := finish (Delivery.pump feed start cs)

theorem chunks (cs : List Bytes) : examine cs = finish (parse cs.flatten) := by
  rw [examine,Delivery.chunk_invariant];rfl

theorem repartition {xs ys} (h : List.flatten xs = List.flatten ys) :
    examine xs = examine ys := by rw [chunks,chunks,h]

def invariant (xs : Bytes) : State → Prop
  | .live i rs t => i = xs.length ∧ rowsOK rs ∧ (∀ b ∈ t, data b) ∧ xs = encode rs ++ t
  | .error i => ∃ a b c, xs = a ++ b::c ∧ i = a.length ∧ (∀ x ∈ a, legal x) ∧ ¬legal b

theorem legal_encode {rs} (h : rowsOK rs) : ∀ b ∈ encode rs, legal b := by
  intro b g
  obtain ⟨r,m,f⟩ := List.mem_flatMap.mp g
  rcases List.mem_append.mp f with d|e
  · exact .inr (h r m b d)
  · exact .inl (List.mem_singleton.mp e)

theorem maintains {xs s} (ok : invariant xs s) (b : Nat) : invariant (xs++[b]) (feed s b) := by
  cases s with
  | error i =>
    obtain ⟨a,u,c,rfl,idx,p,q⟩ := ok
    exact ⟨a,u,c++[b],by simp,idx,p,q⟩
  | live i rs t =>
    obtain ⟨idx,rows,tail,eq⟩ := ok
    simp only [feed]
    split
    · rename_i h
      subst b
      refine ⟨by simp [idx],?_,by simp,?_⟩
      · intro r hr
        rcases List.mem_append.mp hr with x|x
        · exact rows r x
        · rw [List.mem_singleton.mp x]; exact tail
      · simp [eq,encode]
    · rename_i ne
      split
      · rename_i valid
        refine ⟨by simp [idx],rows,?_,by simp [eq]⟩
        intro x hx
        rcases List.mem_append.mp hx with g|g
        · exact tail _ g
        · rw [List.mem_singleton.mp g]; exact valid
      · rename_i bad
        refine ⟨xs,b,[],rfl,idx,?_,fun h => h.elim ne bad⟩
        rw [eq]
        intro x hx
        exact (List.mem_append.mp hx).elim (legal_encode rows x) (fun u => Or.inr (tail _ u))

theorem parse_invariant (xs : Bytes) : invariant xs (parse xs) := by
  suffices ∀ pre s, invariant pre s → invariant (pre++xs) (xs.foldl feed s) from
    this [] start ⟨rfl,by simp [rowsOK],by simp,rfl⟩
  induction xs with
  | nil => intro p s h; simpa
  | cons a xs ih =>
    intro p s h
    simpa using ih _ _ (maintains h a)

theorem first_error {xs i} (h : parse xs = .error i) :
    ∃ a b c, xs = a ++ b::c ∧ i = a.length ∧ (∀ x ∈ a, legal x) ∧ ¬ legal b := by
  have inv := parse_invariant xs
  rw [h] at inv
  exact inv

theorem active {xs} (ok : ∀ b ∈ xs, legal b) :
    ∃ rs t, parse xs = .live xs.length rs t := by
  cases h : parse xs with
  | live i rs t =>
    have inv := parse_invariant xs
    rw [h] at inv
    exact ⟨rs,t,by rw [show i = xs.length from inv.1]⟩
  | error i =>
    obtain ⟨a,b,c,rfl,_,_,bad⟩ := first_error h
    exact False.elim (bad (ok b (by simp)))

theorem refusal {xs b} (ok : ∀ x ∈ xs, legal x) (bad : ¬legal b) (ys : Bytes) :
    parse (xs++b::ys) = .error xs.length := by
  obtain ⟨rs,t,eq⟩ := active ok
  have ne : b ≠ 10 := fun h => bad (.inl h)
  have no : ¬ (32 ≤ b ∧ b < 127) := fun h => bad (.inr h)
  rw [parse,List.foldl_append,List.foldl_cons]
  change ys.foldl feed (feed (parse xs) b) = _
  rw [eq,feed,if_neg ne,if_neg no]
  exact Delivery.absorbs _ _ (fun _ => rfl) _

theorem nul {xs} (ok : ∀ x ∈ xs, legal x) (ys : Bytes) :
    parse (xs ++ 0::ys) = .error xs.length :=
  refusal ok (by simp [legal,data]) ys

theorem progress (r : Bytes) (ok : ∀ b ∈ r, data b) (i : Nat) (rs : List Bytes) (t : Bytes) :
    r.foldl feed (.live i rs t) = .live (i+r.length) rs (t++r) := by
  induction r generalizing i t with
  | nil => simp
  | cons a r ih =>
    have h := ok a (by simp)
    have ne : a ≠ 10 := by unfold data at h; omega
    rw [List.foldl_cons,feed,if_neg ne,if_pos (show 32 ≤ a ∧ a < 127 from h),ih (fun b hb => ok b (by simp [hb]))]
    simp
    omega

theorem encode_from {rs} (ok : rowsOK rs) (i : Nat) (past : List Bytes) :
    (encode rs).foldl feed (.live i past []) =
      .live (i+(encode rs).length) (past++rs) [] := by
  induction rs generalizing i past with
  | nil => simp [encode]
  | cons a rs ih =>
    have valid := ok a (by simp)
    have rest : rowsOK rs := fun x hx => ok x (by simp [hx])
    rw [show encode (a::rs) = (a++[10]) ++ encode rs from rfl,
        List.foldl_append,List.foldl_append,progress a valid]
    simp only [List.foldl_cons,List.foldl_nil,feed,if_true,List.nil_append,ih rest]
    simp
    omega

theorem accepted_iff (xs : Bytes) (rs : List Bytes) :
    finish (parse xs) = .ok rs ↔ rowsOK rs ∧ xs = encode rs := by
  constructor
  · intro h
    have inv := parse_invariant xs
    cases e : parse xs with
    | error i => rw [e] at h; contradiction
    | live i rows t =>
      rw [e,finish] at h
      split at h
      · rename_i z
        cases h
        rw [e] at inv
        exact ⟨inv.2.1,by simpa [z] using inv.2.2.2⟩
      · contradiction
  · rintro ⟨v,rfl⟩
    change finish ((encode rs).foldl feed (.live 0 [] [])) = _
    rw [encode_from v];rfl

theorem injective {a b} (ha : rowsOK a) (hb : rowsOK b) (eq : encode a = encode b) : a = b :=
  Except.ok.inj (((accepted_iff _ _).mpr ⟨ha,rfl⟩).symm.trans
    ((accepted_iff _ _).mpr ⟨hb,eq⟩))

theorem truncated {xs i rs t} (h : parse xs = .live i rs t) (u : t ≠ []) :
    finish (parse xs) = .error xs.length := by
  have a := parse_invariant xs
  rw [h] at a
  rw [h,finish,if_neg u,show i = xs.length from a.1]

example : examine [[65],[10,10],[66,10]] = .ok [[65],[],[66]] := rfl
example : examine [[65],[0],[10]] = .error 1 := rfl
end Stream
