import Frames
/- A path is an independently resolved identifier. The observed inventory is
   assumed exhaustive. References are ordered, and governed within the site. -/
namespace Site
structure File where
  path : Nat
  owner : Nat
  epoch : Nat
  bytes : Delivery.Bytes
  links : List Nat
  deriving DecidableEq

def volume (xs : List File) := (xs.map (fun x => x.bytes.length)).sum
def paths (xs : List File) := xs.map File.path
def governed (epoch cap : Nat) (xs : List File) :=
  decide (xs ≠ [] ∧ (paths xs).Nodup ∧ volume xs ≤ cap) &&
  xs.all (fun r => decide (r.epoch = epoch) && r.links.all (fun k => (paths xs).contains k))

def accept (epoch cap : Nat) (planned seen : List File) :=
  governed epoch cap planned && seen.isPerm planned

def Ready (epoch cap : Nat) (xs : List File) :=
  xs ≠ [] ∧ (paths xs).Nodup ∧ volume xs ≤ cap ∧ ∀ x ∈ xs, x.epoch = epoch ∧ ∀ k ∈ x.links, k ∈ paths xs

variable {n cap : Nat} {ps xs ys : List File}
theorem governed_iff : governed n cap xs = true ↔ Ready n cap xs := by
  simp [governed,Ready,List.all_eq_true,and_assoc]
theorem accept_iff : accept n cap ps xs = true ↔ Ready n cap ps ∧ xs.Perm ps := by
  rw [accept,Bool.and_eq_true_iff,governed_iff,List.isPerm_iff]

theorem same_volume (h : xs.Perm ys) : volume xs = volume ys := by
  unfold volume
  induction h with
  | nil => rfl
  | cons _ _ ih => simp [ih]
  | swap => simp [Nat.add_left_comm]
  | trans _ _ a b => exact a.trans b

theorem transfer (h : xs.Perm ps) (ok : Ready n cap ps) : Ready n cap xs := by
  have paired : (paths xs).Perm (paths ps) := h.map File.path
  have le : volume xs ≤ cap := by rw [same_volume h]; exact ok.2.2.1
  refine ⟨?_,paired.nodup_iff.mpr ok.2.1,le,?_⟩
  · intro hn
    subst xs
    exact ok.1 h.nil_eq.symm
  · intro f m
    obtain ⟨eq,closed⟩ := ok.2.2.2 f (h.subset m)
    exact ⟨eq,fun k mk => paired.symm.subset (closed k mk)⟩

theorem delivered (h : accept n cap ps xs = true) : Ready n cap xs :=
  transfer (accept_iff.mp h).2 (accept_iff.mp h).1

theorem unique_path (ok : Ready n cap xs) {a b : File} (ha : a ∈ xs) (hb : b ∈ xs)
    (same : a.path = b.path) : a = b := by
  have ids := ok.2.1
  unfold paths List.Nodup at ids
  rw [List.pairwise_map] at ids
  let R : File → File → Prop := fun x y => x.path = y.path → x = y
  have p : xs.Pairwise R := ids.imp (fun ne eq => False.elim (ne eq))
  have q : xs.Pairwise (flip R) := ids.imp (fun ne eq => False.elim (ne eq.symm))
  exact List.Pairwise.forall_of_forall_of_flip (fun _ _ _ => rfl) p q ha hb same

theorem resolved (h : accept n cap ps xs = true) {src : File} (m : src ∈ xs)
    {k : Nat} (inbound : k ∈ src.links) :
    ∃ dst ∈ ps, dst ∈ xs ∧ dst.path = k ∧ dst.epoch = n ∧
       ∀ other ∈ xs, other.path = k → other = dst := by
  have ok := delivered h
  obtain ⟨dst,mem,e⟩ := List.mem_map.mp ((ok.2.2.2 src m).2 k inbound)
  exact ⟨dst,(accept_iff.mp h).2.subset mem,mem,e,(ok.2.2.2 dst mem).1,
         fun _ d q => unique_path ok d mem (q.trans e.symm)⟩

theorem no_extra (h : accept n cap ps xs = true) {f : File} (m : f ∈ xs) : f ∈ ps :=
  (accept_iff.mp h).2.subset m

theorem matching_file (h : accept n cap ps xs = true) {a b : File}
    (m : a ∈ ps) (s : b ∈ xs) (path : a.path = b.path) :
    a.owner = b.owner ∧ a.epoch = b.epoch ∧ a.bytes = b.bytes ∧ a.links = b.links := by
  have q := unique_path (accept_iff.mp h).1 m (no_extra h s) path
  rw [q]; exact ⟨rfl,rfl,rfl,rfl⟩

theorem ownership_bound (h : accept n cap ps xs = true) :
    volume xs ≤ cap ∧ (paths xs).Nodup :=
  ⟨(delivered h).2.2.1,(delivered h).2.1⟩

theorem no_split (h : accept n cap ps xs = true) (next : Nat)
    (g : accept next cap ps xs = true) : n = next := by
  have v := delivered h
  obtain ⟨a,m⟩ := List.exists_mem_of_ne_nil _ v.1
  exact (v.2.2.2 a m).1.symm.trans ((delivered g).2.2.2 a m).1

theorem minimal (ok : Ready n cap ps) (c : Nat) :
    (∃ x, accept n c ps x = true) ↔ volume ps ≤ c := by
  constructor
  · rintro ⟨x,a⟩; exact (accept_iff.mp a).1.2.2.1
  · intro le
    exact ⟨ps,accept_iff.mpr ⟨⟨ok.1,ok.2.1,le,ok.2.2.2⟩,List.Perm.refl _⟩⟩

def demands (xs : List File) := xs.map (fun f => Frames.Demand.mk f.path f.bytes.length f.bytes)

theorem streamed {wire : List Frames.Envelope} (h : accept n cap ps xs = true)
    (g : Frames.allStreams (demands ps) wire = true) {f : File} (m : f ∈ xs) :
    Frames.Conforms f.bytes.length (Frames.channel f.path wire) f.bytes ∧
      (Frames.channel f.path wire).count .finish = 1 := by
  have a : Frames.Demand.mk f.path f.bytes.length f.bytes ∈ demands ps :=
    List.mem_map.mpr ⟨f,no_extra h m,rfl⟩
  exact ⟨(Frames.multiplex_iff.mp g).2.2.2 _ a,Frames.all_terminal g a⟩

def demo : List File := [⟨0,6,9,[65],[1,1]⟩,⟨1,6,9,[66],[]⟩]
example : accept 9 2 demo demo.reverse = true := by decide
example : accept 9 1 demo demo = false := by decide
example : accept 9 2 demo [⟨0,6,9,[65],[1]⟩,⟨1,6,9,[66],[]⟩] = false := by decide
example : accept 9 2 demo (demo ++ [⟨2,6,8,[],[]⟩]) = false := by decide
end Site
