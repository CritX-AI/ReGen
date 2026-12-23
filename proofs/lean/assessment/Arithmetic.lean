/- Numeric recovery. Extracted observations refer to the bounded JSON profile.
   Inputs and outputs are typed values. The code parsing those values, the
   renderer and the Linux binary are outside this model. -/
namespace RecoveredNumbers
inductive Op where
  | add | sub | mul | div | rem
  deriving DecidableEq, Repr

def bounded (z : Int) : Option Int :=
  if -9223372036854775808 ≤ z ∧ z ≤ 18446744073709551615 then some z else none

def eval (op : Op) (a b : Int) : Option Int :=
  match op with
  | .add => bounded (a+b)
  | .sub => bounded (a-b)
  | .mul => bounded (a*b)
  | .div => if b ≠ 0 ∧ a = a.tdiv b * b then bounded (a.tdiv b) else none
  | .rem => if b ≠ 0 then bounded (a - a.tdiv b * b) else none

def denotes (op : Op) (a b z : Int) : Prop :=
  -9223372036854775808 ≤ z ∧ z ≤ 18446744073709551615 ∧
  match op with
  | .add => a+b = z
  | .sub => a-b = z
  | .mul => a*b = z
  | .div => b ≠ 0 ∧ a = a.tdiv b * b ∧ a.tdiv b = z
  | .rem => b ≠ 0 ∧ a - a.tdiv b * b = z

theorem bounded_iff (x z : Int) :
    bounded x = some z ↔ x = z ∧ -9223372036854775808 ≤ z ∧ z ≤ 18446744073709551615 := by
  unfold bounded
  split <;> simp <;> omega

theorem eval_iff (op : Op) (a b z : Int) :
    eval op a b = some z ↔ denotes op a b z := by
  cases op <;> simp only [eval, denotes]
  all_goals try split
  all_goals simp only [bounded_iff,reduceCtorEq]
  all_goals grind

theorem unique (op : Op) {a b z w : Int}
    (h : denotes op a b z) (u : denotes op a b w) : z = w :=
  Option.some.inj (((eval_iff op a b z).mpr h).symm.trans ((eval_iff op a b w).mpr u))

def flags (x z : Int) : List Bool :=
  [decide (x=z), decide (x≠z), decide (x<z), decide (x≤z), decide (x>z), decide (x≥z)]

theorem reflexive_flags (z : Int) :
    flags z z = [true,false,false,true,false,true] := by simp [flags]

theorem flags_reflect (x z : Int) :
    flags x z = flags z z ↔ x = z := by
  constructor
  · intro h
    have hh := congrArg List.head? h
    simpa [flags] using hh
  · rintro rfl
    rfl

inductive Outcome where
  | exact | display | comparison | both | refused
  deriving DecidableEq, Repr

def assess (z : Int) (value : Option (Int × List Bool)) : Outcome :=
  match value with
  | none => .refused
  | some (x, fs) =>
    if x = z then (if fs = flags z z then .exact else .comparison)
    else (if fs = flags z z then .display else .both)

theorem exact_iff (z : Int) (v : Option (Int × List Bool)) :
    assess z v = .exact ↔ v = some (z,flags z z) := by
  cases v with
  | none => simp [assess]
  | some pair =>
    obtain ⟨x,fs⟩ := pair
    by_cases h : x=z <;> by_cases k : fs=flags z z <;> simp [assess,h,k]

theorem admission_iff (op : Op) (a b z : Int) (v : Option (Int × List Bool)) :
    (eval op a b = some z ∧ assess z v = .exact) ↔
      (denotes op a b z ∧ v = some (z,flags z z)) := by
  rw [eval_iff,exact_iff]

theorem faithful_conversion_insufficient :
    ∃ (a b z x : Int) (copy : Int → Int),
      eval .add a b = some z ∧ copy x = x ∧ copy x ≠ z ∧ flags (copy x) z ≠ flags z z := by
  refine ⟨9223372036854775809, -9223372036854775808, 1, 0, id, ?_⟩
  decide +kernel

#print axioms bounded_iff
#print axioms eval_iff
#print axioms unique
#print axioms reflexive_flags
#print axioms flags_reflect
#print axioms exact_iff
#print axioms admission_iff
#print axioms faithful_conversion_insufficient

-- json record 1
example : eval .sub (-9223372036854775808) (-9223372036854775808) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 3
example : eval .div (-9223372036854775808) (-9223372036854775808) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 4
example : eval .rem (-9223372036854775808) (-9223372036854775808) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 6
example : eval .sub (-9223372036854775808) (-9007199254740993) = some (-9214364837600034815) ∧
    assess (-9214364837600034815) (some (-9214364837600034815, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 9
example : eval .rem (-9223372036854775808) (-9007199254740993) = some (-9007199254739969) ∧
    assess (-9007199254739969) (some (-9007199254739969, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 11
example : eval .sub (-9223372036854775808) (-9007199254740992) = some (-9214364837600034816) ∧
    assess (-9214364837600034816) (some (-9214364837600034816, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 13
example : eval .div (-9223372036854775808) (-9007199254740992) = some (1024) ∧
    assess (1024) (some (1024, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 14
example : eval .rem (-9223372036854775808) (-9007199254740992) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 16
example : eval .sub (-9223372036854775808) (-3) = some (-9223372036854775805) ∧
    assess (-9223372036854775805) (some (-9223372036854775805, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 19
example : eval .rem (-9223372036854775808) (-3) = some (-2) ∧
    assess (-2) (some (-2, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 21
example : eval .sub (-9223372036854775808) (-1) = some (-9223372036854775807) ∧
    assess (-9223372036854775807) (some (-9223372036854775807, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 22
example : eval .mul (-9223372036854775808) (-1) = some (9223372036854775808) ∧
    assess (9223372036854775808) none = .refused := by decide +kernel

-- json record 23
example : eval .div (-9223372036854775808) (-1) = some (9223372036854775808) ∧
    assess (9223372036854775808) (some (9223372036854775808, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 24
example : eval .rem (-9223372036854775808) (-1) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 25
example : eval .add (-9223372036854775808) (0) = some (-9223372036854775808) ∧
    assess (-9223372036854775808) (some (-9223372036854775808, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 26
example : eval .sub (-9223372036854775808) (0) = some (-9223372036854775808) ∧
    assess (-9223372036854775808) (some (-9223372036854775808, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 27
example : eval .mul (-9223372036854775808) (0) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 30
example : eval .add (-9223372036854775808) (1) = some (-9223372036854775807) ∧
    assess (-9223372036854775807) (some (-9223372036854775807, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 32
example : eval .mul (-9223372036854775808) (1) = some (-9223372036854775808) ∧
    assess (-9223372036854775808) (some (-9223372036854775808, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 33
example : eval .div (-9223372036854775808) (1) = some (-9223372036854775808) ∧
    assess (-9223372036854775808) (some (-9223372036854775808, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 34
example : eval .rem (-9223372036854775808) (1) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 35
example : eval .add (-9223372036854775808) (2) = some (-9223372036854775806) ∧
    assess (-9223372036854775806) (some (-9223372036854775806, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 38
example : eval .div (-9223372036854775808) (2) = some (-4611686018427387904) ∧
    assess (-4611686018427387904) (some (-4611686018427387904, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 39
example : eval .rem (-9223372036854775808) (2) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 40
example : eval .add (-9223372036854775808) (3) = some (-9223372036854775805) ∧
    assess (-9223372036854775805) (some (-9223372036854775805, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 44
example : eval .rem (-9223372036854775808) (3) = some (-2) ∧
    assess (-2) (some (-2, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 45
example : eval .add (-9223372036854775808) (9007199254740992) = some (-9214364837600034816) ∧
    assess (-9214364837600034816) (some (-9214364837600034816, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 48
example : eval .div (-9223372036854775808) (9007199254740992) = some (-1024) ∧
    assess (-1024) (some (-1024, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 49
example : eval .rem (-9223372036854775808) (9007199254740992) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 50
example : eval .add (-9223372036854775808) (9007199254740993) = some (-9214364837600034815) ∧
    assess (-9214364837600034815) (some (-9214364837600034815, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 54
example : eval .rem (-9223372036854775808) (9007199254740993) = some (-9007199254739969) ∧
    assess (-9007199254739969) (some (-9007199254739969, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 55
example : eval .add (-9223372036854775808) (9223372036854775807) = some (-1) ∧
    assess (-1) (some (-1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 59
example : eval .rem (-9223372036854775808) (9223372036854775807) = some (-1) ∧
    assess (-1) (some (-1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 60
example : eval .add (-9223372036854775808) (9223372036854775808) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 63
example : eval .div (-9223372036854775808) (9223372036854775808) = some (-1) ∧
    assess (-1) (some (-1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 64
example : eval .rem (-9223372036854775808) (9223372036854775808) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 65
example : eval .add (-9223372036854775808) (9223372036854775809) = some (1) ∧
    assess (1) (some (0, [false, true, true, true, false, false])) = .both := by decide +kernel

-- json record 69
example : eval .rem (-9223372036854775808) (9223372036854775809) = some (-9223372036854775808) ∧
    assess (-9223372036854775808) (some (-9223372036854775808, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 70
example : eval .add (-9223372036854775808) (18446744073709551615) = some (9223372036854775807) ∧
    assess (9223372036854775807) (some (9223372036854776000, [false, true, false, false, true, true])) = .both := by decide +kernel

-- json record 74
example : eval .rem (-9223372036854775808) (18446744073709551615) = some (-9223372036854775808) ∧
    assess (-9223372036854775808) (some (-9223372036854775808, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 76
example : eval .sub (-9007199254740993) (-9223372036854775808) = some (9214364837600034815) ∧
    assess (9214364837600034815) (some (9214364837600034815, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 79
example : eval .rem (-9007199254740993) (-9223372036854775808) = some (-9007199254740993) ∧
    assess (-9007199254740993) (some (-9007199254740993, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 80
example : eval .add (-9007199254740993) (-9007199254740993) = some (-18014398509481986) ∧
    assess (-18014398509481986) (some (-18014398509481986, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 81
example : eval .sub (-9007199254740993) (-9007199254740993) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 83
example : eval .div (-9007199254740993) (-9007199254740993) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 84
example : eval .rem (-9007199254740993) (-9007199254740993) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 85
example : eval .add (-9007199254740993) (-9007199254740992) = some (-18014398509481985) ∧
    assess (-18014398509481985) (some (-18014398509481985, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 86
example : eval .sub (-9007199254740993) (-9007199254740992) = some (-1) ∧
    assess (-1) (some (-1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 89
example : eval .rem (-9007199254740993) (-9007199254740992) = some (-1) ∧
    assess (-1) (some (-1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 90
example : eval .add (-9007199254740993) (-3) = some (-9007199254740996) ∧
    assess (-9007199254740996) (some (-9007199254740996, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 91
example : eval .sub (-9007199254740993) (-3) = some (-9007199254740990) ∧
    assess (-9007199254740990) (some (-9007199254740990, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 92
example : eval .mul (-9007199254740993) (-3) = some (27021597764222979) ∧
    assess (27021597764222979) (some (27021597764222979, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 93
example : eval .div (-9007199254740993) (-3) = some (3002399751580331) ∧
    assess (3002399751580331) (some (3002399751580331, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 94
example : eval .rem (-9007199254740993) (-3) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 95
example : eval .add (-9007199254740993) (-1) = some (-9007199254740994) ∧
    assess (-9007199254740994) (some (-9007199254740994, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 96
example : eval .sub (-9007199254740993) (-1) = some (-9007199254740992) ∧
    assess (-9007199254740992) (some (-9007199254740992, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 97
example : eval .mul (-9007199254740993) (-1) = some (9007199254740993) ∧
    assess (9007199254740993) (some (9007199254740993, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 98
example : eval .div (-9007199254740993) (-1) = some (9007199254740993) ∧
    assess (9007199254740993) (some (9007199254740993, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 99
example : eval .rem (-9007199254740993) (-1) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 100
example : eval .add (-9007199254740993) (0) = some (-9007199254740993) ∧
    assess (-9007199254740993) (some (-9007199254740993, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 101
example : eval .sub (-9007199254740993) (0) = some (-9007199254740993) ∧
    assess (-9007199254740993) (some (-9007199254740993, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 102
example : eval .mul (-9007199254740993) (0) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 105
example : eval .add (-9007199254740993) (1) = some (-9007199254740992) ∧
    assess (-9007199254740992) (some (-9007199254740992, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 106
example : eval .sub (-9007199254740993) (1) = some (-9007199254740994) ∧
    assess (-9007199254740994) (some (-9007199254740994, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 107
example : eval .mul (-9007199254740993) (1) = some (-9007199254740993) ∧
    assess (-9007199254740993) (some (-9007199254740993, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 108
example : eval .div (-9007199254740993) (1) = some (-9007199254740993) ∧
    assess (-9007199254740993) (some (-9007199254740993, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 109
example : eval .rem (-9007199254740993) (1) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 110
example : eval .add (-9007199254740993) (2) = some (-9007199254740991) ∧
    assess (-9007199254740991) (some (-9007199254740991, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 111
example : eval .sub (-9007199254740993) (2) = some (-9007199254740995) ∧
    assess (-9007199254740995) (some (-9007199254740995, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 112
example : eval .mul (-9007199254740993) (2) = some (-18014398509481986) ∧
    assess (-18014398509481986) (some (-18014398509481986, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 114
example : eval .rem (-9007199254740993) (2) = some (-1) ∧
    assess (-1) (some (-1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 115
example : eval .add (-9007199254740993) (3) = some (-9007199254740990) ∧
    assess (-9007199254740990) (some (-9007199254740990, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 116
example : eval .sub (-9007199254740993) (3) = some (-9007199254740996) ∧
    assess (-9007199254740996) (some (-9007199254740996, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 117
example : eval .mul (-9007199254740993) (3) = some (-27021597764222979) ∧
    assess (-27021597764222979) (some (-27021597764222979, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 118
example : eval .div (-9007199254740993) (3) = some (-3002399751580331) ∧
    assess (-3002399751580331) (some (-3002399751580331, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 119
example : eval .rem (-9007199254740993) (3) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 120
example : eval .add (-9007199254740993) (9007199254740992) = some (-1) ∧
    assess (-1) (some (-1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 121
example : eval .sub (-9007199254740993) (9007199254740992) = some (-18014398509481985) ∧
    assess (-18014398509481985) (some (-18014398509481985, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 124
example : eval .rem (-9007199254740993) (9007199254740992) = some (-1) ∧
    assess (-1) (some (-1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 125
example : eval .add (-9007199254740993) (9007199254740993) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 126
example : eval .sub (-9007199254740993) (9007199254740993) = some (-18014398509481986) ∧
    assess (-18014398509481986) (some (-18014398509481986, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 128
example : eval .div (-9007199254740993) (9007199254740993) = some (-1) ∧
    assess (-1) (some (-1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 129
example : eval .rem (-9007199254740993) (9007199254740993) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 130
example : eval .add (-9007199254740993) (9223372036854775807) = some (9214364837600034814) ∧
    assess (9214364837600034814) (some (9214364837600034814, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 134
example : eval .rem (-9007199254740993) (9223372036854775807) = some (-9007199254740993) ∧
    assess (-9007199254740993) (some (-9007199254740993, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 135
example : eval .add (-9007199254740993) (9223372036854775808) = some (9214364837600034815) ∧
    assess (9214364837600034815) (some (9214364837600035000, [false, true, false, false, true, true])) = .both := by decide +kernel

-- json record 139
example : eval .rem (-9007199254740993) (9223372036854775808) = some (-9007199254740993) ∧
    assess (-9007199254740993) (some (-9007199254740993, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 140
example : eval .add (-9007199254740993) (9223372036854775809) = some (9214364837600034816) ∧
    assess (9214364837600034816) (some (9214364837600035000, [true, false, false, true, false, true])) = .display := by decide +kernel

-- json record 144
example : eval .rem (-9007199254740993) (9223372036854775809) = some (-9007199254740993) ∧
    assess (-9007199254740993) (some (-9007199254740993, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 145
example : eval .add (-9007199254740993) (18446744073709551615) = some (18437736874454810622) ∧
    assess (18437736874454810622) (some (18437736874454810000, [false, true, false, false, true, true])) = .both := by decide +kernel

-- json record 149
example : eval .rem (-9007199254740993) (18446744073709551615) = some (-9007199254740993) ∧
    assess (-9007199254740993) (some (-9007199254740993, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 151
example : eval .sub (-9007199254740992) (-9223372036854775808) = some (9214364837600034816) ∧
    assess (9214364837600034816) (some (9214364837600034816, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 154
example : eval .rem (-9007199254740992) (-9223372036854775808) = some (-9007199254740992) ∧
    assess (-9007199254740992) (some (-9007199254740992, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 155
example : eval .add (-9007199254740992) (-9007199254740993) = some (-18014398509481985) ∧
    assess (-18014398509481985) (some (-18014398509481985, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 156
example : eval .sub (-9007199254740992) (-9007199254740993) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 159
example : eval .rem (-9007199254740992) (-9007199254740993) = some (-9007199254740992) ∧
    assess (-9007199254740992) (some (-9007199254740992, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 160
example : eval .add (-9007199254740992) (-9007199254740992) = some (-18014398509481984) ∧
    assess (-18014398509481984) (some (-18014398509481984, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 161
example : eval .sub (-9007199254740992) (-9007199254740992) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 163
example : eval .div (-9007199254740992) (-9007199254740992) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 164
example : eval .rem (-9007199254740992) (-9007199254740992) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 165
example : eval .add (-9007199254740992) (-3) = some (-9007199254740995) ∧
    assess (-9007199254740995) (some (-9007199254740995, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 166
example : eval .sub (-9007199254740992) (-3) = some (-9007199254740989) ∧
    assess (-9007199254740989) (some (-9007199254740989, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 167
example : eval .mul (-9007199254740992) (-3) = some (27021597764222976) ∧
    assess (27021597764222976) (some (27021597764222976, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 169
example : eval .rem (-9007199254740992) (-3) = some (-2) ∧
    assess (-2) (some (-2, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 170
example : eval .add (-9007199254740992) (-1) = some (-9007199254740993) ∧
    assess (-9007199254740993) (some (-9007199254740993, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 171
example : eval .sub (-9007199254740992) (-1) = some (-9007199254740991) ∧
    assess (-9007199254740991) (some (-9007199254740991, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 172
example : eval .mul (-9007199254740992) (-1) = some (9007199254740992) ∧
    assess (9007199254740992) (some (9007199254740992, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 173
example : eval .div (-9007199254740992) (-1) = some (9007199254740992) ∧
    assess (9007199254740992) (some (9007199254740992, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 174
example : eval .rem (-9007199254740992) (-1) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 175
example : eval .add (-9007199254740992) (0) = some (-9007199254740992) ∧
    assess (-9007199254740992) (some (-9007199254740992, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 176
example : eval .sub (-9007199254740992) (0) = some (-9007199254740992) ∧
    assess (-9007199254740992) (some (-9007199254740992, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 177
example : eval .mul (-9007199254740992) (0) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 180
example : eval .add (-9007199254740992) (1) = some (-9007199254740991) ∧
    assess (-9007199254740991) (some (-9007199254740991, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 181
example : eval .sub (-9007199254740992) (1) = some (-9007199254740993) ∧
    assess (-9007199254740993) (some (-9007199254740993, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 182
example : eval .mul (-9007199254740992) (1) = some (-9007199254740992) ∧
    assess (-9007199254740992) (some (-9007199254740992, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 183
example : eval .div (-9007199254740992) (1) = some (-9007199254740992) ∧
    assess (-9007199254740992) (some (-9007199254740992, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 184
example : eval .rem (-9007199254740992) (1) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 185
example : eval .add (-9007199254740992) (2) = some (-9007199254740990) ∧
    assess (-9007199254740990) (some (-9007199254740990, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 186
example : eval .sub (-9007199254740992) (2) = some (-9007199254740994) ∧
    assess (-9007199254740994) (some (-9007199254740994, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 187
example : eval .mul (-9007199254740992) (2) = some (-18014398509481984) ∧
    assess (-18014398509481984) (some (-18014398509481984, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 188
example : eval .div (-9007199254740992) (2) = some (-4503599627370496) ∧
    assess (-4503599627370496) (some (-4503599627370496, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 189
example : eval .rem (-9007199254740992) (2) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 190
example : eval .add (-9007199254740992) (3) = some (-9007199254740989) ∧
    assess (-9007199254740989) (some (-9007199254740989, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 191
example : eval .sub (-9007199254740992) (3) = some (-9007199254740995) ∧
    assess (-9007199254740995) (some (-9007199254740995, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 192
example : eval .mul (-9007199254740992) (3) = some (-27021597764222976) ∧
    assess (-27021597764222976) (some (-27021597764222976, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 194
example : eval .rem (-9007199254740992) (3) = some (-2) ∧
    assess (-2) (some (-2, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 195
example : eval .add (-9007199254740992) (9007199254740992) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 196
example : eval .sub (-9007199254740992) (9007199254740992) = some (-18014398509481984) ∧
    assess (-18014398509481984) (some (-18014398509481984, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 198
example : eval .div (-9007199254740992) (9007199254740992) = some (-1) ∧
    assess (-1) (some (-1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 199
example : eval .rem (-9007199254740992) (9007199254740992) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 200
example : eval .add (-9007199254740992) (9007199254740993) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 201
example : eval .sub (-9007199254740992) (9007199254740993) = some (-18014398509481985) ∧
    assess (-18014398509481985) (some (-18014398509481985, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 204
example : eval .rem (-9007199254740992) (9007199254740993) = some (-9007199254740992) ∧
    assess (-9007199254740992) (some (-9007199254740992, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 205
example : eval .add (-9007199254740992) (9223372036854775807) = some (9214364837600034815) ∧
    assess (9214364837600034815) (some (9214364837600034815, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 209
example : eval .rem (-9007199254740992) (9223372036854775807) = some (-9007199254740992) ∧
    assess (-9007199254740992) (some (-9007199254740992, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 210
example : eval .add (-9007199254740992) (9223372036854775808) = some (9214364837600034816) ∧
    assess (9214364837600034816) (some (9214364837600035000, [true, false, false, true, false, true])) = .display := by decide +kernel

-- json record 214
example : eval .rem (-9007199254740992) (9223372036854775808) = some (-9007199254740992) ∧
    assess (-9007199254740992) (some (-9007199254740992, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 215
example : eval .add (-9007199254740992) (9223372036854775809) = some (9214364837600034817) ∧
    assess (9214364837600034817) (some (9214364837600035000, [false, true, true, true, false, false])) = .both := by decide +kernel

-- json record 219
example : eval .rem (-9007199254740992) (9223372036854775809) = some (-9007199254740992) ∧
    assess (-9007199254740992) (some (-9007199254740992, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 220
example : eval .add (-9007199254740992) (18446744073709551615) = some (18437736874454810623) ∧
    assess (18437736874454810623) (some (18437736874454810000, [false, true, false, false, true, true])) = .both := by decide +kernel

-- json record 224
example : eval .rem (-9007199254740992) (18446744073709551615) = some (-9007199254740992) ∧
    assess (-9007199254740992) (some (-9007199254740992, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 226
example : eval .sub (-3) (-9223372036854775808) = some (9223372036854775805) ∧
    assess (9223372036854775805) (some (9223372036854775805, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 229
example : eval .rem (-3) (-9223372036854775808) = some (-3) ∧
    assess (-3) (some (-3, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 230
example : eval .add (-3) (-9007199254740993) = some (-9007199254740996) ∧
    assess (-9007199254740996) (some (-9007199254740996, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 231
example : eval .sub (-3) (-9007199254740993) = some (9007199254740990) ∧
    assess (9007199254740990) (some (9007199254740990, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 232
example : eval .mul (-3) (-9007199254740993) = some (27021597764222979) ∧
    assess (27021597764222979) (some (27021597764222979, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 234
example : eval .rem (-3) (-9007199254740993) = some (-3) ∧
    assess (-3) (some (-3, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 235
example : eval .add (-3) (-9007199254740992) = some (-9007199254740995) ∧
    assess (-9007199254740995) (some (-9007199254740995, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 236
example : eval .sub (-3) (-9007199254740992) = some (9007199254740989) ∧
    assess (9007199254740989) (some (9007199254740989, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 237
example : eval .mul (-3) (-9007199254740992) = some (27021597764222976) ∧
    assess (27021597764222976) (some (27021597764222976, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 239
example : eval .rem (-3) (-9007199254740992) = some (-3) ∧
    assess (-3) (some (-3, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 240
example : eval .add (-3) (-3) = some (-6) ∧
    assess (-6) (some (-6, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 241
example : eval .sub (-3) (-3) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 242
example : eval .mul (-3) (-3) = some (9) ∧
    assess (9) (some (9, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 243
example : eval .div (-3) (-3) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 244
example : eval .rem (-3) (-3) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 245
example : eval .add (-3) (-1) = some (-4) ∧
    assess (-4) (some (-4, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 246
example : eval .sub (-3) (-1) = some (-2) ∧
    assess (-2) (some (-2, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 247
example : eval .mul (-3) (-1) = some (3) ∧
    assess (3) (some (3, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 248
example : eval .div (-3) (-1) = some (3) ∧
    assess (3) (some (3, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 249
example : eval .rem (-3) (-1) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 250
example : eval .add (-3) (0) = some (-3) ∧
    assess (-3) (some (-3, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 251
example : eval .sub (-3) (0) = some (-3) ∧
    assess (-3) (some (-3, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 252
example : eval .mul (-3) (0) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 255
example : eval .add (-3) (1) = some (-2) ∧
    assess (-2) (some (-2, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 256
example : eval .sub (-3) (1) = some (-4) ∧
    assess (-4) (some (-4, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 257
example : eval .mul (-3) (1) = some (-3) ∧
    assess (-3) (some (-3, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 258
example : eval .div (-3) (1) = some (-3) ∧
    assess (-3) (some (-3, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 259
example : eval .rem (-3) (1) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 260
example : eval .add (-3) (2) = some (-1) ∧
    assess (-1) (some (-1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 261
example : eval .sub (-3) (2) = some (-5) ∧
    assess (-5) (some (-5, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 262
example : eval .mul (-3) (2) = some (-6) ∧
    assess (-6) (some (-6, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 264
example : eval .rem (-3) (2) = some (-1) ∧
    assess (-1) (some (-1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 265
example : eval .add (-3) (3) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 266
example : eval .sub (-3) (3) = some (-6) ∧
    assess (-6) (some (-6, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 267
example : eval .mul (-3) (3) = some (-9) ∧
    assess (-9) (some (-9, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 268
example : eval .div (-3) (3) = some (-1) ∧
    assess (-1) (some (-1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 269
example : eval .rem (-3) (3) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 270
example : eval .add (-3) (9007199254740992) = some (9007199254740989) ∧
    assess (9007199254740989) (some (9007199254740989, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 271
example : eval .sub (-3) (9007199254740992) = some (-9007199254740995) ∧
    assess (-9007199254740995) (some (-9007199254740995, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 272
example : eval .mul (-3) (9007199254740992) = some (-27021597764222976) ∧
    assess (-27021597764222976) (some (-27021597764222976, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 274
example : eval .rem (-3) (9007199254740992) = some (-3) ∧
    assess (-3) (some (-3, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 275
example : eval .add (-3) (9007199254740993) = some (9007199254740990) ∧
    assess (9007199254740990) (some (9007199254740990, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 276
example : eval .sub (-3) (9007199254740993) = some (-9007199254740996) ∧
    assess (-9007199254740996) (some (-9007199254740996, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 277
example : eval .mul (-3) (9007199254740993) = some (-27021597764222979) ∧
    assess (-27021597764222979) (some (-27021597764222979, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 279
example : eval .rem (-3) (9007199254740993) = some (-3) ∧
    assess (-3) (some (-3, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 280
example : eval .add (-3) (9223372036854775807) = some (9223372036854775804) ∧
    assess (9223372036854775804) (some (9223372036854775804, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 284
example : eval .rem (-3) (9223372036854775807) = some (-3) ∧
    assess (-3) (some (-3, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 285
example : eval .add (-3) (9223372036854775808) = some (9223372036854775805) ∧
    assess (9223372036854775805) (some (9223372036854776000, [false, true, false, false, true, true])) = .both := by decide +kernel

-- json record 289
example : eval .rem (-3) (9223372036854775808) = some (-3) ∧
    assess (-3) (some (-3, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 290
example : eval .add (-3) (9223372036854775809) = some (9223372036854775806) ∧
    assess (9223372036854775806) (some (9223372036854776000, [false, true, false, false, true, true])) = .both := by decide +kernel

-- json record 294
example : eval .rem (-3) (9223372036854775809) = some (-3) ∧
    assess (-3) (some (-3, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 295
example : eval .add (-3) (18446744073709551615) = some (18446744073709551612) ∧
    assess (18446744073709551612) (some (18446744073709552000, [false, true, false, false, true, true])) = .both := by decide +kernel

-- json record 299
example : eval .rem (-3) (18446744073709551615) = some (-3) ∧
    assess (-3) (some (-3, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 301
example : eval .sub (-1) (-9223372036854775808) = some (9223372036854775807) ∧
    assess (9223372036854775807) (some (9223372036854775807, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 302
example : eval .mul (-1) (-9223372036854775808) = some (9223372036854775808) ∧
    assess (9223372036854775808) none = .refused := by decide +kernel

-- json record 304
example : eval .rem (-1) (-9223372036854775808) = some (-1) ∧
    assess (-1) (some (-1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 305
example : eval .add (-1) (-9007199254740993) = some (-9007199254740994) ∧
    assess (-9007199254740994) (some (-9007199254740994, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 306
example : eval .sub (-1) (-9007199254740993) = some (9007199254740992) ∧
    assess (9007199254740992) (some (9007199254740992, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 307
example : eval .mul (-1) (-9007199254740993) = some (9007199254740993) ∧
    assess (9007199254740993) (some (9007199254740993, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 309
example : eval .rem (-1) (-9007199254740993) = some (-1) ∧
    assess (-1) (some (-1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 310
example : eval .add (-1) (-9007199254740992) = some (-9007199254740993) ∧
    assess (-9007199254740993) (some (-9007199254740993, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 311
example : eval .sub (-1) (-9007199254740992) = some (9007199254740991) ∧
    assess (9007199254740991) (some (9007199254740991, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 312
example : eval .mul (-1) (-9007199254740992) = some (9007199254740992) ∧
    assess (9007199254740992) (some (9007199254740992, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 314
example : eval .rem (-1) (-9007199254740992) = some (-1) ∧
    assess (-1) (some (-1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 315
example : eval .add (-1) (-3) = some (-4) ∧
    assess (-4) (some (-4, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 316
example : eval .sub (-1) (-3) = some (2) ∧
    assess (2) (some (2, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 317
example : eval .mul (-1) (-3) = some (3) ∧
    assess (3) (some (3, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 319
example : eval .rem (-1) (-3) = some (-1) ∧
    assess (-1) (some (-1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 320
example : eval .add (-1) (-1) = some (-2) ∧
    assess (-2) (some (-2, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 321
example : eval .sub (-1) (-1) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 322
example : eval .mul (-1) (-1) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 323
example : eval .div (-1) (-1) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 324
example : eval .rem (-1) (-1) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 325
example : eval .add (-1) (0) = some (-1) ∧
    assess (-1) (some (-1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 326
example : eval .sub (-1) (0) = some (-1) ∧
    assess (-1) (some (-1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 327
example : eval .mul (-1) (0) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 330
example : eval .add (-1) (1) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 331
example : eval .sub (-1) (1) = some (-2) ∧
    assess (-2) (some (-2, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 332
example : eval .mul (-1) (1) = some (-1) ∧
    assess (-1) (some (-1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 333
example : eval .div (-1) (1) = some (-1) ∧
    assess (-1) (some (-1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 334
example : eval .rem (-1) (1) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 335
example : eval .add (-1) (2) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 336
example : eval .sub (-1) (2) = some (-3) ∧
    assess (-3) (some (-3, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 337
example : eval .mul (-1) (2) = some (-2) ∧
    assess (-2) (some (-2, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 339
example : eval .rem (-1) (2) = some (-1) ∧
    assess (-1) (some (-1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 340
example : eval .add (-1) (3) = some (2) ∧
    assess (2) (some (2, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 341
example : eval .sub (-1) (3) = some (-4) ∧
    assess (-4) (some (-4, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 342
example : eval .mul (-1) (3) = some (-3) ∧
    assess (-3) (some (-3, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 344
example : eval .rem (-1) (3) = some (-1) ∧
    assess (-1) (some (-1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 345
example : eval .add (-1) (9007199254740992) = some (9007199254740991) ∧
    assess (9007199254740991) (some (9007199254740991, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 346
example : eval .sub (-1) (9007199254740992) = some (-9007199254740993) ∧
    assess (-9007199254740993) (some (-9007199254740993, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 347
example : eval .mul (-1) (9007199254740992) = some (-9007199254740992) ∧
    assess (-9007199254740992) (some (-9007199254740992, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 349
example : eval .rem (-1) (9007199254740992) = some (-1) ∧
    assess (-1) (some (-1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 350
example : eval .add (-1) (9007199254740993) = some (9007199254740992) ∧
    assess (9007199254740992) (some (9007199254740992, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 351
example : eval .sub (-1) (9007199254740993) = some (-9007199254740994) ∧
    assess (-9007199254740994) (some (-9007199254740994, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 352
example : eval .mul (-1) (9007199254740993) = some (-9007199254740993) ∧
    assess (-9007199254740993) (some (-9007199254740993, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 354
example : eval .rem (-1) (9007199254740993) = some (-1) ∧
    assess (-1) (some (-1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 355
example : eval .add (-1) (9223372036854775807) = some (9223372036854775806) ∧
    assess (9223372036854775806) (some (9223372036854775806, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 356
example : eval .sub (-1) (9223372036854775807) = some (-9223372036854775808) ∧
    assess (-9223372036854775808) (some (-9223372036854775808, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 357
example : eval .mul (-1) (9223372036854775807) = some (-9223372036854775807) ∧
    assess (-9223372036854775807) (some (-9223372036854775807, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 359
example : eval .rem (-1) (9223372036854775807) = some (-1) ∧
    assess (-1) (some (-1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 360
example : eval .add (-1) (9223372036854775808) = some (9223372036854775807) ∧
    assess (9223372036854775807) (some (9223372036854776000, [false, true, false, false, true, true])) = .both := by decide +kernel

-- json record 362
example : eval .mul (-1) (9223372036854775808) = some (-9223372036854775808) ∧
    assess (-9223372036854775808) (some (-9223372036854776000, [true, false, false, true, false, true])) = .display := by decide +kernel

-- json record 364
example : eval .rem (-1) (9223372036854775808) = some (-1) ∧
    assess (-1) (some (-1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 365
example : eval .add (-1) (9223372036854775809) = some (9223372036854775808) ∧
    assess (9223372036854775808) (some (9223372036854776000, [true, false, false, true, false, true])) = .display := by decide +kernel

-- json record 369
example : eval .rem (-1) (9223372036854775809) = some (-1) ∧
    assess (-1) (some (-1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 370
example : eval .add (-1) (18446744073709551615) = some (18446744073709551614) ∧
    assess (18446744073709551614) (some (18446744073709552000, [false, true, false, false, true, true])) = .both := by decide +kernel

-- json record 374
example : eval .rem (-1) (18446744073709551615) = some (-1) ∧
    assess (-1) (some (-1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 375
example : eval .add (0) (-9223372036854775808) = some (-9223372036854775808) ∧
    assess (-9223372036854775808) (some (-9223372036854775808, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 376
example : eval .sub (0) (-9223372036854775808) = some (9223372036854775808) ∧
    assess (9223372036854775808) none = .refused := by decide +kernel

-- json record 377
example : eval .mul (0) (-9223372036854775808) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 378
example : eval .div (0) (-9223372036854775808) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 379
example : eval .rem (0) (-9223372036854775808) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 380
example : eval .add (0) (-9007199254740993) = some (-9007199254740993) ∧
    assess (-9007199254740993) (some (-9007199254740993, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 381
example : eval .sub (0) (-9007199254740993) = some (9007199254740993) ∧
    assess (9007199254740993) (some (9007199254740993, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 382
example : eval .mul (0) (-9007199254740993) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 383
example : eval .div (0) (-9007199254740993) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 384
example : eval .rem (0) (-9007199254740993) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 385
example : eval .add (0) (-9007199254740992) = some (-9007199254740992) ∧
    assess (-9007199254740992) (some (-9007199254740992, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 386
example : eval .sub (0) (-9007199254740992) = some (9007199254740992) ∧
    assess (9007199254740992) (some (9007199254740992, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 387
example : eval .mul (0) (-9007199254740992) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 388
example : eval .div (0) (-9007199254740992) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 389
example : eval .rem (0) (-9007199254740992) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 390
example : eval .add (0) (-3) = some (-3) ∧
    assess (-3) (some (-3, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 391
example : eval .sub (0) (-3) = some (3) ∧
    assess (3) (some (3, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 392
example : eval .mul (0) (-3) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 393
example : eval .div (0) (-3) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 394
example : eval .rem (0) (-3) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 395
example : eval .add (0) (-1) = some (-1) ∧
    assess (-1) (some (-1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 396
example : eval .sub (0) (-1) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 397
example : eval .mul (0) (-1) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 398
example : eval .div (0) (-1) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 399
example : eval .rem (0) (-1) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 400
example : eval .add (0) (0) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 401
example : eval .sub (0) (0) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 402
example : eval .mul (0) (0) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 405
example : eval .add (0) (1) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 406
example : eval .sub (0) (1) = some (-1) ∧
    assess (-1) (some (-1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 407
example : eval .mul (0) (1) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 408
example : eval .div (0) (1) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 409
example : eval .rem (0) (1) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 410
example : eval .add (0) (2) = some (2) ∧
    assess (2) (some (2, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 411
example : eval .sub (0) (2) = some (-2) ∧
    assess (-2) (some (-2, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 412
example : eval .mul (0) (2) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 413
example : eval .div (0) (2) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 414
example : eval .rem (0) (2) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 415
example : eval .add (0) (3) = some (3) ∧
    assess (3) (some (3, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 416
example : eval .sub (0) (3) = some (-3) ∧
    assess (-3) (some (-3, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 417
example : eval .mul (0) (3) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 418
example : eval .div (0) (3) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 419
example : eval .rem (0) (3) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 420
example : eval .add (0) (9007199254740992) = some (9007199254740992) ∧
    assess (9007199254740992) (some (9007199254740992, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 421
example : eval .sub (0) (9007199254740992) = some (-9007199254740992) ∧
    assess (-9007199254740992) (some (-9007199254740992, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 422
example : eval .mul (0) (9007199254740992) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 423
example : eval .div (0) (9007199254740992) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 424
example : eval .rem (0) (9007199254740992) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 425
example : eval .add (0) (9007199254740993) = some (9007199254740993) ∧
    assess (9007199254740993) (some (9007199254740993, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 426
example : eval .sub (0) (9007199254740993) = some (-9007199254740993) ∧
    assess (-9007199254740993) (some (-9007199254740993, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 427
example : eval .mul (0) (9007199254740993) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 428
example : eval .div (0) (9007199254740993) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 429
example : eval .rem (0) (9007199254740993) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 430
example : eval .add (0) (9223372036854775807) = some (9223372036854775807) ∧
    assess (9223372036854775807) (some (9223372036854775807, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 431
example : eval .sub (0) (9223372036854775807) = some (-9223372036854775807) ∧
    assess (-9223372036854775807) (some (-9223372036854775807, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 432
example : eval .mul (0) (9223372036854775807) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 433
example : eval .div (0) (9223372036854775807) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 434
example : eval .rem (0) (9223372036854775807) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 435
example : eval .add (0) (9223372036854775808) = some (9223372036854775808) ∧
    assess (9223372036854775808) (some (9223372036854775808, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 436
example : eval .sub (0) (9223372036854775808) = some (-9223372036854775808) ∧
    assess (-9223372036854775808) none = .refused := by decide +kernel

-- json record 437
example : eval .mul (0) (9223372036854775808) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 438
example : eval .div (0) (9223372036854775808) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 439
example : eval .rem (0) (9223372036854775808) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 440
example : eval .add (0) (9223372036854775809) = some (9223372036854775809) ∧
    assess (9223372036854775809) (some (9223372036854775809, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 442
example : eval .mul (0) (9223372036854775809) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 443
example : eval .div (0) (9223372036854775809) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 444
example : eval .rem (0) (9223372036854775809) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 445
example : eval .add (0) (18446744073709551615) = some (18446744073709551615) ∧
    assess (18446744073709551615) (some (18446744073709551615, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 447
example : eval .mul (0) (18446744073709551615) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 448
example : eval .div (0) (18446744073709551615) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 449
example : eval .rem (0) (18446744073709551615) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 450
example : eval .add (1) (-9223372036854775808) = some (-9223372036854775807) ∧
    assess (-9223372036854775807) (some (-9223372036854775807, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 451
example : eval .sub (1) (-9223372036854775808) = some (9223372036854775809) ∧
    assess (9223372036854775809) none = .refused := by decide +kernel

-- json record 452
example : eval .mul (1) (-9223372036854775808) = some (-9223372036854775808) ∧
    assess (-9223372036854775808) (some (-9223372036854775808, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 454
example : eval .rem (1) (-9223372036854775808) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 455
example : eval .add (1) (-9007199254740993) = some (-9007199254740992) ∧
    assess (-9007199254740992) (some (-9007199254740992, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 456
example : eval .sub (1) (-9007199254740993) = some (9007199254740994) ∧
    assess (9007199254740994) (some (9007199254740994, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 457
example : eval .mul (1) (-9007199254740993) = some (-9007199254740993) ∧
    assess (-9007199254740993) (some (-9007199254740993, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 459
example : eval .rem (1) (-9007199254740993) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 460
example : eval .add (1) (-9007199254740992) = some (-9007199254740991) ∧
    assess (-9007199254740991) (some (-9007199254740991, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 461
example : eval .sub (1) (-9007199254740992) = some (9007199254740993) ∧
    assess (9007199254740993) (some (9007199254740993, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 462
example : eval .mul (1) (-9007199254740992) = some (-9007199254740992) ∧
    assess (-9007199254740992) (some (-9007199254740992, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 464
example : eval .rem (1) (-9007199254740992) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 465
example : eval .add (1) (-3) = some (-2) ∧
    assess (-2) (some (-2, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 466
example : eval .sub (1) (-3) = some (4) ∧
    assess (4) (some (4, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 467
example : eval .mul (1) (-3) = some (-3) ∧
    assess (-3) (some (-3, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 469
example : eval .rem (1) (-3) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 470
example : eval .add (1) (-1) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 471
example : eval .sub (1) (-1) = some (2) ∧
    assess (2) (some (2, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 472
example : eval .mul (1) (-1) = some (-1) ∧
    assess (-1) (some (-1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 473
example : eval .div (1) (-1) = some (-1) ∧
    assess (-1) (some (-1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 474
example : eval .rem (1) (-1) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 475
example : eval .add (1) (0) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 476
example : eval .sub (1) (0) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 477
example : eval .mul (1) (0) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 480
example : eval .add (1) (1) = some (2) ∧
    assess (2) (some (2, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 481
example : eval .sub (1) (1) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 482
example : eval .mul (1) (1) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 483
example : eval .div (1) (1) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 484
example : eval .rem (1) (1) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 485
example : eval .add (1) (2) = some (3) ∧
    assess (3) (some (3, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 486
example : eval .sub (1) (2) = some (-1) ∧
    assess (-1) (some (-1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 487
example : eval .mul (1) (2) = some (2) ∧
    assess (2) (some (2, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 489
example : eval .rem (1) (2) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 490
example : eval .add (1) (3) = some (4) ∧
    assess (4) (some (4, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 491
example : eval .sub (1) (3) = some (-2) ∧
    assess (-2) (some (-2, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 492
example : eval .mul (1) (3) = some (3) ∧
    assess (3) (some (3, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 494
example : eval .rem (1) (3) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 495
example : eval .add (1) (9007199254740992) = some (9007199254740993) ∧
    assess (9007199254740993) (some (9007199254740993, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 496
example : eval .sub (1) (9007199254740992) = some (-9007199254740991) ∧
    assess (-9007199254740991) (some (-9007199254740991, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 497
example : eval .mul (1) (9007199254740992) = some (9007199254740992) ∧
    assess (9007199254740992) (some (9007199254740992, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 499
example : eval .rem (1) (9007199254740992) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 500
example : eval .add (1) (9007199254740993) = some (9007199254740994) ∧
    assess (9007199254740994) (some (9007199254740994, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 501
example : eval .sub (1) (9007199254740993) = some (-9007199254740992) ∧
    assess (-9007199254740992) (some (-9007199254740992, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 502
example : eval .mul (1) (9007199254740993) = some (9007199254740993) ∧
    assess (9007199254740993) (some (9007199254740993, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 504
example : eval .rem (1) (9007199254740993) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 505
example : eval .add (1) (9223372036854775807) = some (9223372036854775808) ∧
    assess (9223372036854775808) none = .refused := by decide +kernel

-- json record 506
example : eval .sub (1) (9223372036854775807) = some (-9223372036854775806) ∧
    assess (-9223372036854775806) (some (-9223372036854775806, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 507
example : eval .mul (1) (9223372036854775807) = some (9223372036854775807) ∧
    assess (9223372036854775807) (some (9223372036854775807, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 509
example : eval .rem (1) (9223372036854775807) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 510
example : eval .add (1) (9223372036854775808) = some (9223372036854775809) ∧
    assess (9223372036854775809) (some (9223372036854775809, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 511
example : eval .sub (1) (9223372036854775808) = some (-9223372036854775807) ∧
    assess (-9223372036854775807) none = .refused := by decide +kernel

-- json record 512
example : eval .mul (1) (9223372036854775808) = some (9223372036854775808) ∧
    assess (9223372036854775808) (some (9223372036854775808, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 514
example : eval .rem (1) (9223372036854775808) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 515
example : eval .add (1) (9223372036854775809) = some (9223372036854775810) ∧
    assess (9223372036854775810) (some (9223372036854775810, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 516
example : eval .sub (1) (9223372036854775809) = some (-9223372036854775808) ∧
    assess (-9223372036854775808) none = .refused := by decide +kernel

-- json record 517
example : eval .mul (1) (9223372036854775809) = some (9223372036854775809) ∧
    assess (9223372036854775809) (some (9223372036854775809, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 519
example : eval .rem (1) (9223372036854775809) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 522
example : eval .mul (1) (18446744073709551615) = some (18446744073709551615) ∧
    assess (18446744073709551615) (some (18446744073709551615, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 524
example : eval .rem (1) (18446744073709551615) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 525
example : eval .add (2) (-9223372036854775808) = some (-9223372036854775806) ∧
    assess (-9223372036854775806) (some (-9223372036854775806, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 526
example : eval .sub (2) (-9223372036854775808) = some (9223372036854775810) ∧
    assess (9223372036854775810) none = .refused := by decide +kernel

-- json record 529
example : eval .rem (2) (-9223372036854775808) = some (2) ∧
    assess (2) (some (2, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 530
example : eval .add (2) (-9007199254740993) = some (-9007199254740991) ∧
    assess (-9007199254740991) (some (-9007199254740991, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 531
example : eval .sub (2) (-9007199254740993) = some (9007199254740995) ∧
    assess (9007199254740995) (some (9007199254740995, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 532
example : eval .mul (2) (-9007199254740993) = some (-18014398509481986) ∧
    assess (-18014398509481986) (some (-18014398509481986, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 534
example : eval .rem (2) (-9007199254740993) = some (2) ∧
    assess (2) (some (2, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 535
example : eval .add (2) (-9007199254740992) = some (-9007199254740990) ∧
    assess (-9007199254740990) (some (-9007199254740990, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 536
example : eval .sub (2) (-9007199254740992) = some (9007199254740994) ∧
    assess (9007199254740994) (some (9007199254740994, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 537
example : eval .mul (2) (-9007199254740992) = some (-18014398509481984) ∧
    assess (-18014398509481984) (some (-18014398509481984, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 539
example : eval .rem (2) (-9007199254740992) = some (2) ∧
    assess (2) (some (2, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 540
example : eval .add (2) (-3) = some (-1) ∧
    assess (-1) (some (-1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 541
example : eval .sub (2) (-3) = some (5) ∧
    assess (5) (some (5, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 542
example : eval .mul (2) (-3) = some (-6) ∧
    assess (-6) (some (-6, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 544
example : eval .rem (2) (-3) = some (2) ∧
    assess (2) (some (2, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 545
example : eval .add (2) (-1) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 546
example : eval .sub (2) (-1) = some (3) ∧
    assess (3) (some (3, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 547
example : eval .mul (2) (-1) = some (-2) ∧
    assess (-2) (some (-2, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 548
example : eval .div (2) (-1) = some (-2) ∧
    assess (-2) (some (-2, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 549
example : eval .rem (2) (-1) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 550
example : eval .add (2) (0) = some (2) ∧
    assess (2) (some (2, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 551
example : eval .sub (2) (0) = some (2) ∧
    assess (2) (some (2, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 552
example : eval .mul (2) (0) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 555
example : eval .add (2) (1) = some (3) ∧
    assess (3) (some (3, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 556
example : eval .sub (2) (1) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 557
example : eval .mul (2) (1) = some (2) ∧
    assess (2) (some (2, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 558
example : eval .div (2) (1) = some (2) ∧
    assess (2) (some (2, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 559
example : eval .rem (2) (1) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 560
example : eval .add (2) (2) = some (4) ∧
    assess (4) (some (4, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 561
example : eval .sub (2) (2) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 562
example : eval .mul (2) (2) = some (4) ∧
    assess (4) (some (4, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 563
example : eval .div (2) (2) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 564
example : eval .rem (2) (2) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 565
example : eval .add (2) (3) = some (5) ∧
    assess (5) (some (5, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 566
example : eval .sub (2) (3) = some (-1) ∧
    assess (-1) (some (-1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 567
example : eval .mul (2) (3) = some (6) ∧
    assess (6) (some (6, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 569
example : eval .rem (2) (3) = some (2) ∧
    assess (2) (some (2, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 570
example : eval .add (2) (9007199254740992) = some (9007199254740994) ∧
    assess (9007199254740994) (some (9007199254740994, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 571
example : eval .sub (2) (9007199254740992) = some (-9007199254740990) ∧
    assess (-9007199254740990) (some (-9007199254740990, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 572
example : eval .mul (2) (9007199254740992) = some (18014398509481984) ∧
    assess (18014398509481984) (some (18014398509481984, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 574
example : eval .rem (2) (9007199254740992) = some (2) ∧
    assess (2) (some (2, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 575
example : eval .add (2) (9007199254740993) = some (9007199254740995) ∧
    assess (9007199254740995) (some (9007199254740995, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 576
example : eval .sub (2) (9007199254740993) = some (-9007199254740991) ∧
    assess (-9007199254740991) (some (-9007199254740991, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 577
example : eval .mul (2) (9007199254740993) = some (18014398509481986) ∧
    assess (18014398509481986) (some (18014398509481986, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 579
example : eval .rem (2) (9007199254740993) = some (2) ∧
    assess (2) (some (2, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 580
example : eval .add (2) (9223372036854775807) = some (9223372036854775809) ∧
    assess (9223372036854775809) none = .refused := by decide +kernel

-- json record 581
example : eval .sub (2) (9223372036854775807) = some (-9223372036854775805) ∧
    assess (-9223372036854775805) (some (-9223372036854775805, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 582
example : eval .mul (2) (9223372036854775807) = some (18446744073709551614) ∧
    assess (18446744073709551614) none = .refused := by decide +kernel

-- json record 584
example : eval .rem (2) (9223372036854775807) = some (2) ∧
    assess (2) (some (2, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 585
example : eval .add (2) (9223372036854775808) = some (9223372036854775810) ∧
    assess (9223372036854775810) (some (9223372036854775810, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 586
example : eval .sub (2) (9223372036854775808) = some (-9223372036854775806) ∧
    assess (-9223372036854775806) none = .refused := by decide +kernel

-- json record 589
example : eval .rem (2) (9223372036854775808) = some (2) ∧
    assess (2) (some (2, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 590
example : eval .add (2) (9223372036854775809) = some (9223372036854775811) ∧
    assess (9223372036854775811) (some (9223372036854775811, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 591
example : eval .sub (2) (9223372036854775809) = some (-9223372036854775807) ∧
    assess (-9223372036854775807) none = .refused := by decide +kernel

-- json record 594
example : eval .rem (2) (9223372036854775809) = some (2) ∧
    assess (2) (some (2, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 599
example : eval .rem (2) (18446744073709551615) = some (2) ∧
    assess (2) (some (2, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 600
example : eval .add (3) (-9223372036854775808) = some (-9223372036854775805) ∧
    assess (-9223372036854775805) (some (-9223372036854775805, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 601
example : eval .sub (3) (-9223372036854775808) = some (9223372036854775811) ∧
    assess (9223372036854775811) none = .refused := by decide +kernel

-- json record 604
example : eval .rem (3) (-9223372036854775808) = some (3) ∧
    assess (3) (some (3, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 605
example : eval .add (3) (-9007199254740993) = some (-9007199254740990) ∧
    assess (-9007199254740990) (some (-9007199254740990, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 606
example : eval .sub (3) (-9007199254740993) = some (9007199254740996) ∧
    assess (9007199254740996) (some (9007199254740996, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 607
example : eval .mul (3) (-9007199254740993) = some (-27021597764222979) ∧
    assess (-27021597764222979) (some (-27021597764222979, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 609
example : eval .rem (3) (-9007199254740993) = some (3) ∧
    assess (3) (some (3, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 610
example : eval .add (3) (-9007199254740992) = some (-9007199254740989) ∧
    assess (-9007199254740989) (some (-9007199254740989, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 611
example : eval .sub (3) (-9007199254740992) = some (9007199254740995) ∧
    assess (9007199254740995) (some (9007199254740995, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 612
example : eval .mul (3) (-9007199254740992) = some (-27021597764222976) ∧
    assess (-27021597764222976) (some (-27021597764222976, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 614
example : eval .rem (3) (-9007199254740992) = some (3) ∧
    assess (3) (some (3, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 615
example : eval .add (3) (-3) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 616
example : eval .sub (3) (-3) = some (6) ∧
    assess (6) (some (6, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 617
example : eval .mul (3) (-3) = some (-9) ∧
    assess (-9) (some (-9, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 618
example : eval .div (3) (-3) = some (-1) ∧
    assess (-1) (some (-1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 619
example : eval .rem (3) (-3) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 620
example : eval .add (3) (-1) = some (2) ∧
    assess (2) (some (2, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 621
example : eval .sub (3) (-1) = some (4) ∧
    assess (4) (some (4, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 622
example : eval .mul (3) (-1) = some (-3) ∧
    assess (-3) (some (-3, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 623
example : eval .div (3) (-1) = some (-3) ∧
    assess (-3) (some (-3, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 624
example : eval .rem (3) (-1) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 625
example : eval .add (3) (0) = some (3) ∧
    assess (3) (some (3, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 626
example : eval .sub (3) (0) = some (3) ∧
    assess (3) (some (3, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 627
example : eval .mul (3) (0) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 630
example : eval .add (3) (1) = some (4) ∧
    assess (4) (some (4, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 631
example : eval .sub (3) (1) = some (2) ∧
    assess (2) (some (2, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 632
example : eval .mul (3) (1) = some (3) ∧
    assess (3) (some (3, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 633
example : eval .div (3) (1) = some (3) ∧
    assess (3) (some (3, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 634
example : eval .rem (3) (1) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 635
example : eval .add (3) (2) = some (5) ∧
    assess (5) (some (5, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 636
example : eval .sub (3) (2) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 637
example : eval .mul (3) (2) = some (6) ∧
    assess (6) (some (6, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 639
example : eval .rem (3) (2) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 640
example : eval .add (3) (3) = some (6) ∧
    assess (6) (some (6, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 641
example : eval .sub (3) (3) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 642
example : eval .mul (3) (3) = some (9) ∧
    assess (9) (some (9, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 643
example : eval .div (3) (3) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 644
example : eval .rem (3) (3) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 645
example : eval .add (3) (9007199254740992) = some (9007199254740995) ∧
    assess (9007199254740995) (some (9007199254740995, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 646
example : eval .sub (3) (9007199254740992) = some (-9007199254740989) ∧
    assess (-9007199254740989) (some (-9007199254740989, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 647
example : eval .mul (3) (9007199254740992) = some (27021597764222976) ∧
    assess (27021597764222976) (some (27021597764222976, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 649
example : eval .rem (3) (9007199254740992) = some (3) ∧
    assess (3) (some (3, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 650
example : eval .add (3) (9007199254740993) = some (9007199254740996) ∧
    assess (9007199254740996) (some (9007199254740996, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 651
example : eval .sub (3) (9007199254740993) = some (-9007199254740990) ∧
    assess (-9007199254740990) (some (-9007199254740990, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 652
example : eval .mul (3) (9007199254740993) = some (27021597764222979) ∧
    assess (27021597764222979) (some (27021597764222979, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 654
example : eval .rem (3) (9007199254740993) = some (3) ∧
    assess (3) (some (3, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 655
example : eval .add (3) (9223372036854775807) = some (9223372036854775810) ∧
    assess (9223372036854775810) none = .refused := by decide +kernel

-- json record 656
example : eval .sub (3) (9223372036854775807) = some (-9223372036854775804) ∧
    assess (-9223372036854775804) (some (-9223372036854775804, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 659
example : eval .rem (3) (9223372036854775807) = some (3) ∧
    assess (3) (some (3, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 660
example : eval .add (3) (9223372036854775808) = some (9223372036854775811) ∧
    assess (9223372036854775811) (some (9223372036854775811, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 661
example : eval .sub (3) (9223372036854775808) = some (-9223372036854775805) ∧
    assess (-9223372036854775805) none = .refused := by decide +kernel

-- json record 664
example : eval .rem (3) (9223372036854775808) = some (3) ∧
    assess (3) (some (3, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 665
example : eval .add (3) (9223372036854775809) = some (9223372036854775812) ∧
    assess (9223372036854775812) (some (9223372036854775812, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 666
example : eval .sub (3) (9223372036854775809) = some (-9223372036854775806) ∧
    assess (-9223372036854775806) none = .refused := by decide +kernel

-- json record 669
example : eval .rem (3) (9223372036854775809) = some (3) ∧
    assess (3) (some (3, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 674
example : eval .rem (3) (18446744073709551615) = some (3) ∧
    assess (3) (some (3, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 675
example : eval .add (9007199254740992) (-9223372036854775808) = some (-9214364837600034816) ∧
    assess (-9214364837600034816) (some (-9214364837600034816, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 676
example : eval .sub (9007199254740992) (-9223372036854775808) = some (9232379236109516800) ∧
    assess (9232379236109516800) none = .refused := by decide +kernel

-- json record 679
example : eval .rem (9007199254740992) (-9223372036854775808) = some (9007199254740992) ∧
    assess (9007199254740992) (some (9007199254740992, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 680
example : eval .add (9007199254740992) (-9007199254740993) = some (-1) ∧
    assess (-1) (some (-1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 681
example : eval .sub (9007199254740992) (-9007199254740993) = some (18014398509481985) ∧
    assess (18014398509481985) (some (18014398509481985, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 684
example : eval .rem (9007199254740992) (-9007199254740993) = some (9007199254740992) ∧
    assess (9007199254740992) (some (9007199254740992, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 685
example : eval .add (9007199254740992) (-9007199254740992) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 686
example : eval .sub (9007199254740992) (-9007199254740992) = some (18014398509481984) ∧
    assess (18014398509481984) (some (18014398509481984, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 688
example : eval .div (9007199254740992) (-9007199254740992) = some (-1) ∧
    assess (-1) (some (-1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 689
example : eval .rem (9007199254740992) (-9007199254740992) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 690
example : eval .add (9007199254740992) (-3) = some (9007199254740989) ∧
    assess (9007199254740989) (some (9007199254740989, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 691
example : eval .sub (9007199254740992) (-3) = some (9007199254740995) ∧
    assess (9007199254740995) (some (9007199254740995, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 692
example : eval .mul (9007199254740992) (-3) = some (-27021597764222976) ∧
    assess (-27021597764222976) (some (-27021597764222976, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 694
example : eval .rem (9007199254740992) (-3) = some (2) ∧
    assess (2) (some (2, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 695
example : eval .add (9007199254740992) (-1) = some (9007199254740991) ∧
    assess (9007199254740991) (some (9007199254740991, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 696
example : eval .sub (9007199254740992) (-1) = some (9007199254740993) ∧
    assess (9007199254740993) (some (9007199254740993, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 697
example : eval .mul (9007199254740992) (-1) = some (-9007199254740992) ∧
    assess (-9007199254740992) (some (-9007199254740992, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 698
example : eval .div (9007199254740992) (-1) = some (-9007199254740992) ∧
    assess (-9007199254740992) (some (-9007199254740992, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 699
example : eval .rem (9007199254740992) (-1) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 700
example : eval .add (9007199254740992) (0) = some (9007199254740992) ∧
    assess (9007199254740992) (some (9007199254740992, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 701
example : eval .sub (9007199254740992) (0) = some (9007199254740992) ∧
    assess (9007199254740992) (some (9007199254740992, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 702
example : eval .mul (9007199254740992) (0) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 705
example : eval .add (9007199254740992) (1) = some (9007199254740993) ∧
    assess (9007199254740993) (some (9007199254740993, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 706
example : eval .sub (9007199254740992) (1) = some (9007199254740991) ∧
    assess (9007199254740991) (some (9007199254740991, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 707
example : eval .mul (9007199254740992) (1) = some (9007199254740992) ∧
    assess (9007199254740992) (some (9007199254740992, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 708
example : eval .div (9007199254740992) (1) = some (9007199254740992) ∧
    assess (9007199254740992) (some (9007199254740992, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 709
example : eval .rem (9007199254740992) (1) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 710
example : eval .add (9007199254740992) (2) = some (9007199254740994) ∧
    assess (9007199254740994) (some (9007199254740994, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 711
example : eval .sub (9007199254740992) (2) = some (9007199254740990) ∧
    assess (9007199254740990) (some (9007199254740990, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 712
example : eval .mul (9007199254740992) (2) = some (18014398509481984) ∧
    assess (18014398509481984) (some (18014398509481984, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 713
example : eval .div (9007199254740992) (2) = some (4503599627370496) ∧
    assess (4503599627370496) (some (4503599627370496, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 714
example : eval .rem (9007199254740992) (2) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 715
example : eval .add (9007199254740992) (3) = some (9007199254740995) ∧
    assess (9007199254740995) (some (9007199254740995, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 716
example : eval .sub (9007199254740992) (3) = some (9007199254740989) ∧
    assess (9007199254740989) (some (9007199254740989, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 717
example : eval .mul (9007199254740992) (3) = some (27021597764222976) ∧
    assess (27021597764222976) (some (27021597764222976, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 719
example : eval .rem (9007199254740992) (3) = some (2) ∧
    assess (2) (some (2, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 720
example : eval .add (9007199254740992) (9007199254740992) = some (18014398509481984) ∧
    assess (18014398509481984) (some (18014398509481984, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 721
example : eval .sub (9007199254740992) (9007199254740992) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 723
example : eval .div (9007199254740992) (9007199254740992) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 724
example : eval .rem (9007199254740992) (9007199254740992) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 725
example : eval .add (9007199254740992) (9007199254740993) = some (18014398509481985) ∧
    assess (18014398509481985) (some (18014398509481985, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 726
example : eval .sub (9007199254740992) (9007199254740993) = some (-1) ∧
    assess (-1) (some (-1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 729
example : eval .rem (9007199254740992) (9007199254740993) = some (9007199254740992) ∧
    assess (9007199254740992) (some (9007199254740992, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 730
example : eval .add (9007199254740992) (9223372036854775807) = some (9232379236109516799) ∧
    assess (9232379236109516799) none = .refused := by decide +kernel

-- json record 731
example : eval .sub (9007199254740992) (9223372036854775807) = some (-9214364837600034815) ∧
    assess (-9214364837600034815) (some (-9214364837600034815, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 734
example : eval .rem (9007199254740992) (9223372036854775807) = some (9007199254740992) ∧
    assess (9007199254740992) (some (9007199254740992, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 735
example : eval .add (9007199254740992) (9223372036854775808) = some (9232379236109516800) ∧
    assess (9232379236109516800) (some (9232379236109516800, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 736
example : eval .sub (9007199254740992) (9223372036854775808) = some (-9214364837600034816) ∧
    assess (-9214364837600034816) none = .refused := by decide +kernel

-- json record 739
example : eval .rem (9007199254740992) (9223372036854775808) = some (9007199254740992) ∧
    assess (9007199254740992) (some (9007199254740992, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 740
example : eval .add (9007199254740992) (9223372036854775809) = some (9232379236109516801) ∧
    assess (9232379236109516801) (some (9232379236109516801, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 741
example : eval .sub (9007199254740992) (9223372036854775809) = some (-9214364837600034817) ∧
    assess (-9214364837600034817) none = .refused := by decide +kernel

-- json record 744
example : eval .rem (9007199254740992) (9223372036854775809) = some (9007199254740992) ∧
    assess (9007199254740992) (some (9007199254740992, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 749
example : eval .rem (9007199254740992) (18446744073709551615) = some (9007199254740992) ∧
    assess (9007199254740992) (some (9007199254740992, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 750
example : eval .add (9007199254740993) (-9223372036854775808) = some (-9214364837600034815) ∧
    assess (-9214364837600034815) (some (-9214364837600034815, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 751
example : eval .sub (9007199254740993) (-9223372036854775808) = some (9232379236109516801) ∧
    assess (9232379236109516801) none = .refused := by decide +kernel

-- json record 754
example : eval .rem (9007199254740993) (-9223372036854775808) = some (9007199254740993) ∧
    assess (9007199254740993) (some (9007199254740993, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 755
example : eval .add (9007199254740993) (-9007199254740993) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 756
example : eval .sub (9007199254740993) (-9007199254740993) = some (18014398509481986) ∧
    assess (18014398509481986) (some (18014398509481986, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 758
example : eval .div (9007199254740993) (-9007199254740993) = some (-1) ∧
    assess (-1) (some (-1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 759
example : eval .rem (9007199254740993) (-9007199254740993) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 760
example : eval .add (9007199254740993) (-9007199254740992) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 761
example : eval .sub (9007199254740993) (-9007199254740992) = some (18014398509481985) ∧
    assess (18014398509481985) (some (18014398509481985, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 764
example : eval .rem (9007199254740993) (-9007199254740992) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 765
example : eval .add (9007199254740993) (-3) = some (9007199254740990) ∧
    assess (9007199254740990) (some (9007199254740990, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 766
example : eval .sub (9007199254740993) (-3) = some (9007199254740996) ∧
    assess (9007199254740996) (some (9007199254740996, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 767
example : eval .mul (9007199254740993) (-3) = some (-27021597764222979) ∧
    assess (-27021597764222979) (some (-27021597764222979, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 768
example : eval .div (9007199254740993) (-3) = some (-3002399751580331) ∧
    assess (-3002399751580331) (some (-3002399751580331, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 769
example : eval .rem (9007199254740993) (-3) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 770
example : eval .add (9007199254740993) (-1) = some (9007199254740992) ∧
    assess (9007199254740992) (some (9007199254740992, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 771
example : eval .sub (9007199254740993) (-1) = some (9007199254740994) ∧
    assess (9007199254740994) (some (9007199254740994, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 772
example : eval .mul (9007199254740993) (-1) = some (-9007199254740993) ∧
    assess (-9007199254740993) (some (-9007199254740993, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 773
example : eval .div (9007199254740993) (-1) = some (-9007199254740993) ∧
    assess (-9007199254740993) (some (-9007199254740993, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 774
example : eval .rem (9007199254740993) (-1) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 775
example : eval .add (9007199254740993) (0) = some (9007199254740993) ∧
    assess (9007199254740993) (some (9007199254740993, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 776
example : eval .sub (9007199254740993) (0) = some (9007199254740993) ∧
    assess (9007199254740993) (some (9007199254740993, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 777
example : eval .mul (9007199254740993) (0) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 780
example : eval .add (9007199254740993) (1) = some (9007199254740994) ∧
    assess (9007199254740994) (some (9007199254740994, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 781
example : eval .sub (9007199254740993) (1) = some (9007199254740992) ∧
    assess (9007199254740992) (some (9007199254740992, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 782
example : eval .mul (9007199254740993) (1) = some (9007199254740993) ∧
    assess (9007199254740993) (some (9007199254740993, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 783
example : eval .div (9007199254740993) (1) = some (9007199254740993) ∧
    assess (9007199254740993) (some (9007199254740993, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 784
example : eval .rem (9007199254740993) (1) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 785
example : eval .add (9007199254740993) (2) = some (9007199254740995) ∧
    assess (9007199254740995) (some (9007199254740995, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 786
example : eval .sub (9007199254740993) (2) = some (9007199254740991) ∧
    assess (9007199254740991) (some (9007199254740991, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 787
example : eval .mul (9007199254740993) (2) = some (18014398509481986) ∧
    assess (18014398509481986) (some (18014398509481986, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 789
example : eval .rem (9007199254740993) (2) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 790
example : eval .add (9007199254740993) (3) = some (9007199254740996) ∧
    assess (9007199254740996) (some (9007199254740996, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 791
example : eval .sub (9007199254740993) (3) = some (9007199254740990) ∧
    assess (9007199254740990) (some (9007199254740990, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 792
example : eval .mul (9007199254740993) (3) = some (27021597764222979) ∧
    assess (27021597764222979) (some (27021597764222979, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 793
example : eval .div (9007199254740993) (3) = some (3002399751580331) ∧
    assess (3002399751580331) (some (3002399751580331, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 794
example : eval .rem (9007199254740993) (3) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 795
example : eval .add (9007199254740993) (9007199254740992) = some (18014398509481985) ∧
    assess (18014398509481985) (some (18014398509481985, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 796
example : eval .sub (9007199254740993) (9007199254740992) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 799
example : eval .rem (9007199254740993) (9007199254740992) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 800
example : eval .add (9007199254740993) (9007199254740993) = some (18014398509481986) ∧
    assess (18014398509481986) (some (18014398509481986, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 801
example : eval .sub (9007199254740993) (9007199254740993) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 803
example : eval .div (9007199254740993) (9007199254740993) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 804
example : eval .rem (9007199254740993) (9007199254740993) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 805
example : eval .add (9007199254740993) (9223372036854775807) = some (9232379236109516800) ∧
    assess (9232379236109516800) none = .refused := by decide +kernel

-- json record 806
example : eval .sub (9007199254740993) (9223372036854775807) = some (-9214364837600034814) ∧
    assess (-9214364837600034814) (some (-9214364837600034814, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 809
example : eval .rem (9007199254740993) (9223372036854775807) = some (9007199254740993) ∧
    assess (9007199254740993) (some (9007199254740993, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 810
example : eval .add (9007199254740993) (9223372036854775808) = some (9232379236109516801) ∧
    assess (9232379236109516801) (some (9232379236109516801, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 811
example : eval .sub (9007199254740993) (9223372036854775808) = some (-9214364837600034815) ∧
    assess (-9214364837600034815) none = .refused := by decide +kernel

-- json record 814
example : eval .rem (9007199254740993) (9223372036854775808) = some (9007199254740993) ∧
    assess (9007199254740993) (some (9007199254740993, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 815
example : eval .add (9007199254740993) (9223372036854775809) = some (9232379236109516802) ∧
    assess (9232379236109516802) (some (9232379236109516802, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 816
example : eval .sub (9007199254740993) (9223372036854775809) = some (-9214364837600034816) ∧
    assess (-9214364837600034816) none = .refused := by decide +kernel

-- json record 819
example : eval .rem (9007199254740993) (9223372036854775809) = some (9007199254740993) ∧
    assess (9007199254740993) (some (9007199254740993, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 824
example : eval .rem (9007199254740993) (18446744073709551615) = some (9007199254740993) ∧
    assess (9007199254740993) (some (9007199254740993, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 825
example : eval .add (9223372036854775807) (-9223372036854775808) = some (-1) ∧
    assess (-1) (some (-1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 826
example : eval .sub (9223372036854775807) (-9223372036854775808) = some (18446744073709551615) ∧
    assess (18446744073709551615) none = .refused := by decide +kernel

-- json record 829
example : eval .rem (9223372036854775807) (-9223372036854775808) = some (9223372036854775807) ∧
    assess (9223372036854775807) (some (9223372036854775807, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 830
example : eval .add (9223372036854775807) (-9007199254740993) = some (9214364837600034814) ∧
    assess (9214364837600034814) (some (9214364837600034814, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 831
example : eval .sub (9223372036854775807) (-9007199254740993) = some (9232379236109516800) ∧
    assess (9232379236109516800) none = .refused := by decide +kernel

-- json record 834
example : eval .rem (9223372036854775807) (-9007199254740993) = some (9007199254739968) ∧
    assess (9007199254739968) (some (9007199254739968, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 835
example : eval .add (9223372036854775807) (-9007199254740992) = some (9214364837600034815) ∧
    assess (9214364837600034815) (some (9214364837600034815, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 836
example : eval .sub (9223372036854775807) (-9007199254740992) = some (9232379236109516799) ∧
    assess (9232379236109516799) none = .refused := by decide +kernel

-- json record 839
example : eval .rem (9223372036854775807) (-9007199254740992) = some (9007199254740991) ∧
    assess (9007199254740991) (some (9007199254740991, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 840
example : eval .add (9223372036854775807) (-3) = some (9223372036854775804) ∧
    assess (9223372036854775804) (some (9223372036854775804, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 841
example : eval .sub (9223372036854775807) (-3) = some (9223372036854775810) ∧
    assess (9223372036854775810) none = .refused := by decide +kernel

-- json record 844
example : eval .rem (9223372036854775807) (-3) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 845
example : eval .add (9223372036854775807) (-1) = some (9223372036854775806) ∧
    assess (9223372036854775806) (some (9223372036854775806, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 846
example : eval .sub (9223372036854775807) (-1) = some (9223372036854775808) ∧
    assess (9223372036854775808) none = .refused := by decide +kernel

-- json record 847
example : eval .mul (9223372036854775807) (-1) = some (-9223372036854775807) ∧
    assess (-9223372036854775807) (some (-9223372036854775807, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 848
example : eval .div (9223372036854775807) (-1) = some (-9223372036854775807) ∧
    assess (-9223372036854775807) (some (-9223372036854775807, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 849
example : eval .rem (9223372036854775807) (-1) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 850
example : eval .add (9223372036854775807) (0) = some (9223372036854775807) ∧
    assess (9223372036854775807) (some (9223372036854775807, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 851
example : eval .sub (9223372036854775807) (0) = some (9223372036854775807) ∧
    assess (9223372036854775807) (some (9223372036854775807, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 852
example : eval .mul (9223372036854775807) (0) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 855
example : eval .add (9223372036854775807) (1) = some (9223372036854775808) ∧
    assess (9223372036854775808) none = .refused := by decide +kernel

-- json record 856
example : eval .sub (9223372036854775807) (1) = some (9223372036854775806) ∧
    assess (9223372036854775806) (some (9223372036854775806, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 857
example : eval .mul (9223372036854775807) (1) = some (9223372036854775807) ∧
    assess (9223372036854775807) (some (9223372036854775807, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 858
example : eval .div (9223372036854775807) (1) = some (9223372036854775807) ∧
    assess (9223372036854775807) (some (9223372036854775807, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 859
example : eval .rem (9223372036854775807) (1) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 860
example : eval .add (9223372036854775807) (2) = some (9223372036854775809) ∧
    assess (9223372036854775809) none = .refused := by decide +kernel

-- json record 861
example : eval .sub (9223372036854775807) (2) = some (9223372036854775805) ∧
    assess (9223372036854775805) (some (9223372036854775805, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 862
example : eval .mul (9223372036854775807) (2) = some (18446744073709551614) ∧
    assess (18446744073709551614) none = .refused := by decide +kernel

-- json record 864
example : eval .rem (9223372036854775807) (2) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 865
example : eval .add (9223372036854775807) (3) = some (9223372036854775810) ∧
    assess (9223372036854775810) none = .refused := by decide +kernel

-- json record 866
example : eval .sub (9223372036854775807) (3) = some (9223372036854775804) ∧
    assess (9223372036854775804) (some (9223372036854775804, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 869
example : eval .rem (9223372036854775807) (3) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 870
example : eval .add (9223372036854775807) (9007199254740992) = some (9232379236109516799) ∧
    assess (9232379236109516799) none = .refused := by decide +kernel

-- json record 871
example : eval .sub (9223372036854775807) (9007199254740992) = some (9214364837600034815) ∧
    assess (9214364837600034815) (some (9214364837600034815, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 874
example : eval .rem (9223372036854775807) (9007199254740992) = some (9007199254740991) ∧
    assess (9007199254740991) (some (9007199254740991, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 875
example : eval .add (9223372036854775807) (9007199254740993) = some (9232379236109516800) ∧
    assess (9232379236109516800) none = .refused := by decide +kernel

-- json record 876
example : eval .sub (9223372036854775807) (9007199254740993) = some (9214364837600034814) ∧
    assess (9214364837600034814) (some (9214364837600034814, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 879
example : eval .rem (9223372036854775807) (9007199254740993) = some (9007199254739968) ∧
    assess (9007199254739968) (some (9007199254739968, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 880
example : eval .add (9223372036854775807) (9223372036854775807) = some (18446744073709551614) ∧
    assess (18446744073709551614) none = .refused := by decide +kernel

-- json record 881
example : eval .sub (9223372036854775807) (9223372036854775807) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 883
example : eval .div (9223372036854775807) (9223372036854775807) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 884
example : eval .rem (9223372036854775807) (9223372036854775807) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 885
example : eval .add (9223372036854775807) (9223372036854775808) = some (18446744073709551615) ∧
    assess (18446744073709551615) (some (18446744073709551615, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 886
example : eval .sub (9223372036854775807) (9223372036854775808) = some (-1) ∧
    assess (-1) none = .refused := by decide +kernel

-- json record 889
example : eval .rem (9223372036854775807) (9223372036854775808) = some (9223372036854775807) ∧
    assess (9223372036854775807) (some (9223372036854775807, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 891
example : eval .sub (9223372036854775807) (9223372036854775809) = some (-2) ∧
    assess (-2) none = .refused := by decide +kernel

-- json record 894
example : eval .rem (9223372036854775807) (9223372036854775809) = some (9223372036854775807) ∧
    assess (9223372036854775807) (some (9223372036854775807, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 896
example : eval .sub (9223372036854775807) (18446744073709551615) = some (-9223372036854775808) ∧
    assess (-9223372036854775808) none = .refused := by decide +kernel

-- json record 899
example : eval .rem (9223372036854775807) (18446744073709551615) = some (9223372036854775807) ∧
    assess (9223372036854775807) (some (9223372036854775807, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 900
example : eval .add (9223372036854775808) (-9223372036854775808) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 903
example : eval .div (9223372036854775808) (-9223372036854775808) = some (-1) ∧
    assess (-1) (some (-1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 904
example : eval .rem (9223372036854775808) (-9223372036854775808) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 905
example : eval .add (9223372036854775808) (-9007199254740993) = some (9214364837600034815) ∧
    assess (9214364837600034815) (some (9214364837600035000, [false, true, false, false, true, true])) = .both := by decide +kernel

-- json record 906
example : eval .sub (9223372036854775808) (-9007199254740993) = some (9232379236109516801) ∧
    assess (9232379236109516801) (some (9232379236109517000, [false, true, true, true, false, false])) = .both := by decide +kernel

-- json record 909
example : eval .rem (9223372036854775808) (-9007199254740993) = some (9007199254739969) ∧
    assess (9007199254739969) (some (9007199254739969, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 910
example : eval .add (9223372036854775808) (-9007199254740992) = some (9214364837600034816) ∧
    assess (9214364837600034816) (some (9214364837600035000, [true, false, false, true, false, true])) = .display := by decide +kernel

-- json record 911
example : eval .sub (9223372036854775808) (-9007199254740992) = some (9232379236109516800) ∧
    assess (9232379236109516800) (some (9232379236109517000, [true, false, false, true, false, true])) = .display := by decide +kernel

-- json record 913
example : eval .div (9223372036854775808) (-9007199254740992) = some (-1024) ∧
    assess (-1024) (some (-1024, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 914
example : eval .rem (9223372036854775808) (-9007199254740992) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 915
example : eval .add (9223372036854775808) (-3) = some (9223372036854775805) ∧
    assess (9223372036854775805) (some (9223372036854776000, [false, true, false, false, true, true])) = .both := by decide +kernel

-- json record 916
example : eval .sub (9223372036854775808) (-3) = some (9223372036854775811) ∧
    assess (9223372036854775811) (some (9223372036854776000, [false, true, true, true, false, false])) = .both := by decide +kernel

-- json record 919
example : eval .rem (9223372036854775808) (-3) = some (2) ∧
    assess (2) (some (2, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 920
example : eval .add (9223372036854775808) (-1) = some (9223372036854775807) ∧
    assess (9223372036854775807) (some (9223372036854776000, [false, true, false, false, true, true])) = .both := by decide +kernel

-- json record 921
example : eval .sub (9223372036854775808) (-1) = some (9223372036854775809) ∧
    assess (9223372036854775809) (some (9223372036854776000, [false, true, true, true, false, false])) = .both := by decide +kernel

-- json record 922
example : eval .mul (9223372036854775808) (-1) = some (-9223372036854775808) ∧
    assess (-9223372036854775808) (some (-9223372036854776000, [true, false, false, true, false, true])) = .display := by decide +kernel

-- json record 923
example : eval .div (9223372036854775808) (-1) = some (-9223372036854775808) ∧
    assess (-9223372036854775808) (some (-9223372036854775808, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 924
example : eval .rem (9223372036854775808) (-1) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 925
example : eval .add (9223372036854775808) (0) = some (9223372036854775808) ∧
    assess (9223372036854775808) (some (9223372036854775808, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 926
example : eval .sub (9223372036854775808) (0) = some (9223372036854775808) ∧
    assess (9223372036854775808) (some (9223372036854775808, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 927
example : eval .mul (9223372036854775808) (0) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 930
example : eval .add (9223372036854775808) (1) = some (9223372036854775809) ∧
    assess (9223372036854775809) (some (9223372036854775809, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 931
example : eval .sub (9223372036854775808) (1) = some (9223372036854775807) ∧
    assess (9223372036854775807) (some (9223372036854775807, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 932
example : eval .mul (9223372036854775808) (1) = some (9223372036854775808) ∧
    assess (9223372036854775808) (some (9223372036854775808, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 933
example : eval .div (9223372036854775808) (1) = some (9223372036854775808) ∧
    assess (9223372036854775808) (some (9223372036854775808, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 934
example : eval .rem (9223372036854775808) (1) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 935
example : eval .add (9223372036854775808) (2) = some (9223372036854775810) ∧
    assess (9223372036854775810) (some (9223372036854775810, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 936
example : eval .sub (9223372036854775808) (2) = some (9223372036854775806) ∧
    assess (9223372036854775806) (some (9223372036854775806, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 938
example : eval .div (9223372036854775808) (2) = some (4611686018427387904) ∧
    assess (4611686018427387904) (some (4611686018427387904, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 939
example : eval .rem (9223372036854775808) (2) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 940
example : eval .add (9223372036854775808) (3) = some (9223372036854775811) ∧
    assess (9223372036854775811) (some (9223372036854775811, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 941
example : eval .sub (9223372036854775808) (3) = some (9223372036854775805) ∧
    assess (9223372036854775805) (some (9223372036854775805, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 944
example : eval .rem (9223372036854775808) (3) = some (2) ∧
    assess (2) (some (2, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 945
example : eval .add (9223372036854775808) (9007199254740992) = some (9232379236109516800) ∧
    assess (9232379236109516800) (some (9232379236109516800, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 946
example : eval .sub (9223372036854775808) (9007199254740992) = some (9214364837600034816) ∧
    assess (9214364837600034816) (some (9214364837600034816, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 948
example : eval .div (9223372036854775808) (9007199254740992) = some (1024) ∧
    assess (1024) (some (1024, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 949
example : eval .rem (9223372036854775808) (9007199254740992) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 950
example : eval .add (9223372036854775808) (9007199254740993) = some (9232379236109516801) ∧
    assess (9232379236109516801) (some (9232379236109516801, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 951
example : eval .sub (9223372036854775808) (9007199254740993) = some (9214364837600034815) ∧
    assess (9214364837600034815) (some (9214364837600034815, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 954
example : eval .rem (9223372036854775808) (9007199254740993) = some (9007199254739969) ∧
    assess (9007199254739969) (some (9007199254739969, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 955
example : eval .add (9223372036854775808) (9223372036854775807) = some (18446744073709551615) ∧
    assess (18446744073709551615) (some (18446744073709551615, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 956
example : eval .sub (9223372036854775808) (9223372036854775807) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 959
example : eval .rem (9223372036854775808) (9223372036854775807) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 961
example : eval .sub (9223372036854775808) (9223372036854775808) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 963
example : eval .div (9223372036854775808) (9223372036854775808) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 964
example : eval .rem (9223372036854775808) (9223372036854775808) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 966
example : eval .sub (9223372036854775808) (9223372036854775809) = some (-1) ∧
    assess (-1) none = .refused := by decide +kernel

-- json record 969
example : eval .rem (9223372036854775808) (9223372036854775809) = some (9223372036854775808) ∧
    assess (9223372036854775808) (some (9223372036854775808, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 971
example : eval .sub (9223372036854775808) (18446744073709551615) = some (-9223372036854775807) ∧
    assess (-9223372036854775807) none = .refused := by decide +kernel

-- json record 974
example : eval .rem (9223372036854775808) (18446744073709551615) = some (9223372036854775808) ∧
    assess (9223372036854775808) (some (9223372036854775808, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 975
example : eval .add (9223372036854775809) (-9223372036854775808) = some (1) ∧
    assess (1) (some (0, [false, true, true, true, false, false])) = .both := by decide +kernel

-- json record 979
example : eval .rem (9223372036854775809) (-9223372036854775808) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 980
example : eval .add (9223372036854775809) (-9007199254740993) = some (9214364837600034816) ∧
    assess (9214364837600034816) (some (9214364837600035000, [true, false, false, true, false, true])) = .display := by decide +kernel

-- json record 981
example : eval .sub (9223372036854775809) (-9007199254740993) = some (9232379236109516802) ∧
    assess (9232379236109516802) (some (9232379236109517000, [false, true, true, true, false, false])) = .both := by decide +kernel

-- json record 984
example : eval .rem (9223372036854775809) (-9007199254740993) = some (9007199254739970) ∧
    assess (9007199254739970) (some (9007199254739970, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 985
example : eval .add (9223372036854775809) (-9007199254740992) = some (9214364837600034817) ∧
    assess (9214364837600034817) (some (9214364837600035000, [false, true, true, true, false, false])) = .both := by decide +kernel

-- json record 986
example : eval .sub (9223372036854775809) (-9007199254740992) = some (9232379236109516801) ∧
    assess (9232379236109516801) (some (9232379236109517000, [false, true, true, true, false, false])) = .both := by decide +kernel

-- json record 989
example : eval .rem (9223372036854775809) (-9007199254740992) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 990
example : eval .add (9223372036854775809) (-3) = some (9223372036854775806) ∧
    assess (9223372036854775806) (some (9223372036854776000, [false, true, false, false, true, true])) = .both := by decide +kernel

-- json record 991
example : eval .sub (9223372036854775809) (-3) = some (9223372036854775812) ∧
    assess (9223372036854775812) (some (9223372036854776000, [false, true, true, true, false, false])) = .both := by decide +kernel

-- json record 993
example : eval .div (9223372036854775809) (-3) = some (-3074457345618258603) ∧
    assess (-3074457345618258603) (some (-3074457345618258603, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 994
example : eval .rem (9223372036854775809) (-3) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 995
example : eval .add (9223372036854775809) (-1) = some (9223372036854775808) ∧
    assess (9223372036854775808) (some (9223372036854776000, [true, false, false, true, false, true])) = .display := by decide +kernel

-- json record 996
example : eval .sub (9223372036854775809) (-1) = some (9223372036854775810) ∧
    assess (9223372036854775810) (some (9223372036854776000, [false, true, true, true, false, false])) = .both := by decide +kernel

-- json record 999
example : eval .rem (9223372036854775809) (-1) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 1000
example : eval .add (9223372036854775809) (0) = some (9223372036854775809) ∧
    assess (9223372036854775809) (some (9223372036854775809, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 1001
example : eval .sub (9223372036854775809) (0) = some (9223372036854775809) ∧
    assess (9223372036854775809) (some (9223372036854775809, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 1002
example : eval .mul (9223372036854775809) (0) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 1005
example : eval .add (9223372036854775809) (1) = some (9223372036854775810) ∧
    assess (9223372036854775810) (some (9223372036854775810, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 1006
example : eval .sub (9223372036854775809) (1) = some (9223372036854775808) ∧
    assess (9223372036854775808) (some (9223372036854775808, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 1007
example : eval .mul (9223372036854775809) (1) = some (9223372036854775809) ∧
    assess (9223372036854775809) (some (9223372036854775809, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 1008
example : eval .div (9223372036854775809) (1) = some (9223372036854775809) ∧
    assess (9223372036854775809) (some (9223372036854775809, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 1009
example : eval .rem (9223372036854775809) (1) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 1010
example : eval .add (9223372036854775809) (2) = some (9223372036854775811) ∧
    assess (9223372036854775811) (some (9223372036854775811, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 1011
example : eval .sub (9223372036854775809) (2) = some (9223372036854775807) ∧
    assess (9223372036854775807) (some (9223372036854775807, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 1014
example : eval .rem (9223372036854775809) (2) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 1015
example : eval .add (9223372036854775809) (3) = some (9223372036854775812) ∧
    assess (9223372036854775812) (some (9223372036854775812, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 1016
example : eval .sub (9223372036854775809) (3) = some (9223372036854775806) ∧
    assess (9223372036854775806) (some (9223372036854775806, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 1018
example : eval .div (9223372036854775809) (3) = some (3074457345618258603) ∧
    assess (3074457345618258603) (some (3074457345618258603, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 1019
example : eval .rem (9223372036854775809) (3) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 1020
example : eval .add (9223372036854775809) (9007199254740992) = some (9232379236109516801) ∧
    assess (9232379236109516801) (some (9232379236109516801, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 1021
example : eval .sub (9223372036854775809) (9007199254740992) = some (9214364837600034817) ∧
    assess (9214364837600034817) (some (9214364837600034817, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 1024
example : eval .rem (9223372036854775809) (9007199254740992) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 1025
example : eval .add (9223372036854775809) (9007199254740993) = some (9232379236109516802) ∧
    assess (9232379236109516802) (some (9232379236109516802, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 1026
example : eval .sub (9223372036854775809) (9007199254740993) = some (9214364837600034816) ∧
    assess (9214364837600034816) (some (9214364837600034816, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 1029
example : eval .rem (9223372036854775809) (9007199254740993) = some (9007199254739970) ∧
    assess (9007199254739970) (some (9007199254739970, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 1031
example : eval .sub (9223372036854775809) (9223372036854775807) = some (2) ∧
    assess (2) (some (2, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 1034
example : eval .rem (9223372036854775809) (9223372036854775807) = some (2) ∧
    assess (2) (some (2, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 1036
example : eval .sub (9223372036854775809) (9223372036854775808) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 1039
example : eval .rem (9223372036854775809) (9223372036854775808) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 1041
example : eval .sub (9223372036854775809) (9223372036854775809) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 1043
example : eval .div (9223372036854775809) (9223372036854775809) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 1044
example : eval .rem (9223372036854775809) (9223372036854775809) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 1046
example : eval .sub (9223372036854775809) (18446744073709551615) = some (-9223372036854775806) ∧
    assess (-9223372036854775806) none = .refused := by decide +kernel

-- json record 1049
example : eval .rem (9223372036854775809) (18446744073709551615) = some (9223372036854775809) ∧
    assess (9223372036854775809) (some (9223372036854775809, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 1050
example : eval .add (18446744073709551615) (-9223372036854775808) = some (9223372036854775807) ∧
    assess (9223372036854775807) (some (9223372036854776000, [false, true, false, false, true, true])) = .both := by decide +kernel

-- json record 1054
example : eval .rem (18446744073709551615) (-9223372036854775808) = some (9223372036854775807) ∧
    assess (9223372036854775807) (some (9223372036854775807, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 1055
example : eval .add (18446744073709551615) (-9007199254740993) = some (18437736874454810622) ∧
    assess (18437736874454810622) (some (18437736874454810000, [false, true, false, false, true, true])) = .both := by decide +kernel

-- json record 1059
example : eval .rem (18446744073709551615) (-9007199254740993) = some (9007199254738944) ∧
    assess (9007199254738944) (some (9007199254738944, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 1060
example : eval .add (18446744073709551615) (-9007199254740992) = some (18437736874454810623) ∧
    assess (18437736874454810623) (some (18437736874454810000, [false, true, false, false, true, true])) = .both := by decide +kernel

-- json record 1064
example : eval .rem (18446744073709551615) (-9007199254740992) = some (9007199254740991) ∧
    assess (9007199254740991) (some (9007199254740991, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 1065
example : eval .add (18446744073709551615) (-3) = some (18446744073709551612) ∧
    assess (18446744073709551612) (some (18446744073709552000, [false, true, false, false, true, true])) = .both := by decide +kernel

-- json record 1068
example : eval .div (18446744073709551615) (-3) = some (-6148914691236517205) ∧
    assess (-6148914691236517205) (some (-6148914691236517205, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 1069
example : eval .rem (18446744073709551615) (-3) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 1070
example : eval .add (18446744073709551615) (-1) = some (18446744073709551614) ∧
    assess (18446744073709551614) (some (18446744073709552000, [false, true, false, false, true, true])) = .both := by decide +kernel

-- json record 1074
example : eval .rem (18446744073709551615) (-1) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 1075
example : eval .add (18446744073709551615) (0) = some (18446744073709551615) ∧
    assess (18446744073709551615) (some (18446744073709551615, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 1076
example : eval .sub (18446744073709551615) (0) = some (18446744073709551615) ∧
    assess (18446744073709551615) (some (18446744073709551615, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 1077
example : eval .mul (18446744073709551615) (0) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 1081
example : eval .sub (18446744073709551615) (1) = some (18446744073709551614) ∧
    assess (18446744073709551614) (some (18446744073709551614, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 1082
example : eval .mul (18446744073709551615) (1) = some (18446744073709551615) ∧
    assess (18446744073709551615) (some (18446744073709551615, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 1083
example : eval .div (18446744073709551615) (1) = some (18446744073709551615) ∧
    assess (18446744073709551615) (some (18446744073709551615, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 1084
example : eval .rem (18446744073709551615) (1) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 1086
example : eval .sub (18446744073709551615) (2) = some (18446744073709551613) ∧
    assess (18446744073709551613) (some (18446744073709551613, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 1089
example : eval .rem (18446744073709551615) (2) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 1091
example : eval .sub (18446744073709551615) (3) = some (18446744073709551612) ∧
    assess (18446744073709551612) (some (18446744073709551612, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 1093
example : eval .div (18446744073709551615) (3) = some (6148914691236517205) ∧
    assess (6148914691236517205) (some (6148914691236517205, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 1094
example : eval .rem (18446744073709551615) (3) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 1096
example : eval .sub (18446744073709551615) (9007199254740992) = some (18437736874454810623) ∧
    assess (18437736874454810623) (some (18437736874454810623, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 1099
example : eval .rem (18446744073709551615) (9007199254740992) = some (9007199254740991) ∧
    assess (9007199254740991) (some (9007199254740991, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 1101
example : eval .sub (18446744073709551615) (9007199254740993) = some (18437736874454810622) ∧
    assess (18437736874454810622) (some (18437736874454810622, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 1104
example : eval .rem (18446744073709551615) (9007199254740993) = some (9007199254738944) ∧
    assess (9007199254738944) (some (9007199254738944, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 1106
example : eval .sub (18446744073709551615) (9223372036854775807) = some (9223372036854775808) ∧
    assess (9223372036854775808) (some (9223372036854775808, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 1109
example : eval .rem (18446744073709551615) (9223372036854775807) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 1111
example : eval .sub (18446744073709551615) (9223372036854775808) = some (9223372036854775807) ∧
    assess (9223372036854775807) (some (9223372036854775807, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 1114
example : eval .rem (18446744073709551615) (9223372036854775808) = some (9223372036854775807) ∧
    assess (9223372036854775807) (some (9223372036854775807, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 1116
example : eval .sub (18446744073709551615) (9223372036854775809) = some (9223372036854775806) ∧
    assess (9223372036854775806) (some (9223372036854775806, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 1119
example : eval .rem (18446744073709551615) (9223372036854775809) = some (9223372036854775806) ∧
    assess (9223372036854775806) (some (9223372036854775806, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 1121
example : eval .sub (18446744073709551615) (18446744073709551615) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 1123
example : eval .div (18446744073709551615) (18446744073709551615) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- json record 1124
example : eval .rem (18446744073709551615) (18446744073709551615) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1126
example : eval .sub (-9223372036854775808) (-9223372036854775808) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1128
example : eval .div (-9223372036854775808) (-9223372036854775808) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1129
example : eval .rem (-9223372036854775808) (-9223372036854775808) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1131
example : eval .sub (-9223372036854775808) (-9007199254740993) = some (-9214364837600034815) ∧
    assess (-9214364837600034815) (some (-9214364837600034815, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1134
example : eval .rem (-9223372036854775808) (-9007199254740993) = some (-9007199254739969) ∧
    assess (-9007199254739969) (some (-9007199254739969, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1136
example : eval .sub (-9223372036854775808) (-9007199254740992) = some (-9214364837600034816) ∧
    assess (-9214364837600034816) (some (-9214364837600034816, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1138
example : eval .div (-9223372036854775808) (-9007199254740992) = some (1024) ∧
    assess (1024) (some (1024, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1139
example : eval .rem (-9223372036854775808) (-9007199254740992) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1141
example : eval .sub (-9223372036854775808) (-3) = some (-9223372036854775805) ∧
    assess (-9223372036854775805) (some (-9223372036854775805, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1144
example : eval .rem (-9223372036854775808) (-3) = some (-2) ∧
    assess (-2) (some (-2, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1146
example : eval .sub (-9223372036854775808) (-1) = some (-9223372036854775807) ∧
    assess (-9223372036854775807) (some (-9223372036854775807, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1147
example : eval .mul (-9223372036854775808) (-1) = some (9223372036854775808) ∧
    assess (9223372036854775808) none = .refused := by decide +kernel

-- literal record 1148
example : eval .div (-9223372036854775808) (-1) = some (9223372036854775808) ∧
    assess (9223372036854775808) (some (9223372036854775808, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1149
example : eval .rem (-9223372036854775808) (-1) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1150
example : eval .add (-9223372036854775808) (0) = some (-9223372036854775808) ∧
    assess (-9223372036854775808) (some (-9223372036854775808, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1151
example : eval .sub (-9223372036854775808) (0) = some (-9223372036854775808) ∧
    assess (-9223372036854775808) (some (-9223372036854775808, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1152
example : eval .mul (-9223372036854775808) (0) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1155
example : eval .add (-9223372036854775808) (1) = some (-9223372036854775807) ∧
    assess (-9223372036854775807) (some (-9223372036854775807, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1157
example : eval .mul (-9223372036854775808) (1) = some (-9223372036854775808) ∧
    assess (-9223372036854775808) (some (-9223372036854775808, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1158
example : eval .div (-9223372036854775808) (1) = some (-9223372036854775808) ∧
    assess (-9223372036854775808) (some (-9223372036854775808, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1159
example : eval .rem (-9223372036854775808) (1) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1160
example : eval .add (-9223372036854775808) (2) = some (-9223372036854775806) ∧
    assess (-9223372036854775806) (some (-9223372036854775806, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1163
example : eval .div (-9223372036854775808) (2) = some (-4611686018427387904) ∧
    assess (-4611686018427387904) (some (-4611686018427387904, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1164
example : eval .rem (-9223372036854775808) (2) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1165
example : eval .add (-9223372036854775808) (3) = some (-9223372036854775805) ∧
    assess (-9223372036854775805) (some (-9223372036854775805, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1169
example : eval .rem (-9223372036854775808) (3) = some (-2) ∧
    assess (-2) (some (-2, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1170
example : eval .add (-9223372036854775808) (9007199254740992) = some (-9214364837600034816) ∧
    assess (-9214364837600034816) (some (-9214364837600034816, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1173
example : eval .div (-9223372036854775808) (9007199254740992) = some (-1024) ∧
    assess (-1024) (some (-1024, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1174
example : eval .rem (-9223372036854775808) (9007199254740992) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1175
example : eval .add (-9223372036854775808) (9007199254740993) = some (-9214364837600034815) ∧
    assess (-9214364837600034815) (some (-9214364837600034815, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1179
example : eval .rem (-9223372036854775808) (9007199254740993) = some (-9007199254739969) ∧
    assess (-9007199254739969) (some (-9007199254739969, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1180
example : eval .add (-9223372036854775808) (9223372036854775807) = some (-1) ∧
    assess (-1) (some (-1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1184
example : eval .rem (-9223372036854775808) (9223372036854775807) = some (-1) ∧
    assess (-1) (some (-1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1185
example : eval .add (-9223372036854775808) (9223372036854775808) = some (0) ∧
    assess (0) none = .refused := by decide +kernel

-- literal record 1188
example : eval .div (-9223372036854775808) (9223372036854775808) = some (-1) ∧
    assess (-1) none = .refused := by decide +kernel

-- literal record 1189
example : eval .rem (-9223372036854775808) (9223372036854775808) = some (0) ∧
    assess (0) none = .refused := by decide +kernel

-- literal record 1190
example : eval .add (-9223372036854775808) (9223372036854775809) = some (1) ∧
    assess (1) none = .refused := by decide +kernel

-- literal record 1194
example : eval .rem (-9223372036854775808) (9223372036854775809) = some (-9223372036854775808) ∧
    assess (-9223372036854775808) none = .refused := by decide +kernel

-- literal record 1195
example : eval .add (-9223372036854775808) (18446744073709551615) = some (9223372036854775807) ∧
    assess (9223372036854775807) none = .refused := by decide +kernel

-- literal record 1199
example : eval .rem (-9223372036854775808) (18446744073709551615) = some (-9223372036854775808) ∧
    assess (-9223372036854775808) none = .refused := by decide +kernel

-- literal record 1201
example : eval .sub (-9007199254740993) (-9223372036854775808) = some (9214364837600034815) ∧
    assess (9214364837600034815) (some (9214364837600034815, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1204
example : eval .rem (-9007199254740993) (-9223372036854775808) = some (-9007199254740993) ∧
    assess (-9007199254740993) (some (-9007199254740993, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1205
example : eval .add (-9007199254740993) (-9007199254740993) = some (-18014398509481986) ∧
    assess (-18014398509481986) (some (-18014398509481986, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1206
example : eval .sub (-9007199254740993) (-9007199254740993) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1208
example : eval .div (-9007199254740993) (-9007199254740993) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1209
example : eval .rem (-9007199254740993) (-9007199254740993) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1210
example : eval .add (-9007199254740993) (-9007199254740992) = some (-18014398509481985) ∧
    assess (-18014398509481985) (some (-18014398509481985, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1211
example : eval .sub (-9007199254740993) (-9007199254740992) = some (-1) ∧
    assess (-1) (some (-1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1214
example : eval .rem (-9007199254740993) (-9007199254740992) = some (-1) ∧
    assess (-1) (some (-1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1215
example : eval .add (-9007199254740993) (-3) = some (-9007199254740996) ∧
    assess (-9007199254740996) (some (-9007199254740996, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1216
example : eval .sub (-9007199254740993) (-3) = some (-9007199254740990) ∧
    assess (-9007199254740990) (some (-9007199254740990, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1217
example : eval .mul (-9007199254740993) (-3) = some (27021597764222979) ∧
    assess (27021597764222979) (some (27021597764222979, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1218
example : eval .div (-9007199254740993) (-3) = some (3002399751580331) ∧
    assess (3002399751580331) (some (3002399751580331, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1219
example : eval .rem (-9007199254740993) (-3) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1220
example : eval .add (-9007199254740993) (-1) = some (-9007199254740994) ∧
    assess (-9007199254740994) (some (-9007199254740994, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1221
example : eval .sub (-9007199254740993) (-1) = some (-9007199254740992) ∧
    assess (-9007199254740992) (some (-9007199254740992, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1222
example : eval .mul (-9007199254740993) (-1) = some (9007199254740993) ∧
    assess (9007199254740993) (some (9007199254740993, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1223
example : eval .div (-9007199254740993) (-1) = some (9007199254740993) ∧
    assess (9007199254740993) (some (9007199254740993, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1224
example : eval .rem (-9007199254740993) (-1) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1225
example : eval .add (-9007199254740993) (0) = some (-9007199254740993) ∧
    assess (-9007199254740993) (some (-9007199254740993, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1226
example : eval .sub (-9007199254740993) (0) = some (-9007199254740993) ∧
    assess (-9007199254740993) (some (-9007199254740993, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1227
example : eval .mul (-9007199254740993) (0) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1230
example : eval .add (-9007199254740993) (1) = some (-9007199254740992) ∧
    assess (-9007199254740992) (some (-9007199254740992, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1231
example : eval .sub (-9007199254740993) (1) = some (-9007199254740994) ∧
    assess (-9007199254740994) (some (-9007199254740994, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1232
example : eval .mul (-9007199254740993) (1) = some (-9007199254740993) ∧
    assess (-9007199254740993) (some (-9007199254740993, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1233
example : eval .div (-9007199254740993) (1) = some (-9007199254740993) ∧
    assess (-9007199254740993) (some (-9007199254740993, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1234
example : eval .rem (-9007199254740993) (1) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1235
example : eval .add (-9007199254740993) (2) = some (-9007199254740991) ∧
    assess (-9007199254740991) (some (-9007199254740991, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1236
example : eval .sub (-9007199254740993) (2) = some (-9007199254740995) ∧
    assess (-9007199254740995) (some (-9007199254740995, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1237
example : eval .mul (-9007199254740993) (2) = some (-18014398509481986) ∧
    assess (-18014398509481986) (some (-18014398509481986, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1239
example : eval .rem (-9007199254740993) (2) = some (-1) ∧
    assess (-1) (some (-1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1240
example : eval .add (-9007199254740993) (3) = some (-9007199254740990) ∧
    assess (-9007199254740990) (some (-9007199254740990, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1241
example : eval .sub (-9007199254740993) (3) = some (-9007199254740996) ∧
    assess (-9007199254740996) (some (-9007199254740996, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1242
example : eval .mul (-9007199254740993) (3) = some (-27021597764222979) ∧
    assess (-27021597764222979) (some (-27021597764222979, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1243
example : eval .div (-9007199254740993) (3) = some (-3002399751580331) ∧
    assess (-3002399751580331) (some (-3002399751580331, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1244
example : eval .rem (-9007199254740993) (3) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1245
example : eval .add (-9007199254740993) (9007199254740992) = some (-1) ∧
    assess (-1) (some (-1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1246
example : eval .sub (-9007199254740993) (9007199254740992) = some (-18014398509481985) ∧
    assess (-18014398509481985) (some (-18014398509481985, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1249
example : eval .rem (-9007199254740993) (9007199254740992) = some (-1) ∧
    assess (-1) (some (-1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1250
example : eval .add (-9007199254740993) (9007199254740993) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1251
example : eval .sub (-9007199254740993) (9007199254740993) = some (-18014398509481986) ∧
    assess (-18014398509481986) (some (-18014398509481986, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1253
example : eval .div (-9007199254740993) (9007199254740993) = some (-1) ∧
    assess (-1) (some (-1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1254
example : eval .rem (-9007199254740993) (9007199254740993) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1255
example : eval .add (-9007199254740993) (9223372036854775807) = some (9214364837600034814) ∧
    assess (9214364837600034814) (some (9214364837600034814, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1259
example : eval .rem (-9007199254740993) (9223372036854775807) = some (-9007199254740993) ∧
    assess (-9007199254740993) (some (-9007199254740993, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1260
example : eval .add (-9007199254740993) (9223372036854775808) = some (9214364837600034815) ∧
    assess (9214364837600034815) none = .refused := by decide +kernel

-- literal record 1264
example : eval .rem (-9007199254740993) (9223372036854775808) = some (-9007199254740993) ∧
    assess (-9007199254740993) none = .refused := by decide +kernel

-- literal record 1265
example : eval .add (-9007199254740993) (9223372036854775809) = some (9214364837600034816) ∧
    assess (9214364837600034816) none = .refused := by decide +kernel

-- literal record 1269
example : eval .rem (-9007199254740993) (9223372036854775809) = some (-9007199254740993) ∧
    assess (-9007199254740993) none = .refused := by decide +kernel

-- literal record 1270
example : eval .add (-9007199254740993) (18446744073709551615) = some (18437736874454810622) ∧
    assess (18437736874454810622) none = .refused := by decide +kernel

-- literal record 1274
example : eval .rem (-9007199254740993) (18446744073709551615) = some (-9007199254740993) ∧
    assess (-9007199254740993) none = .refused := by decide +kernel

-- literal record 1276
example : eval .sub (-9007199254740992) (-9223372036854775808) = some (9214364837600034816) ∧
    assess (9214364837600034816) (some (9214364837600034816, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1279
example : eval .rem (-9007199254740992) (-9223372036854775808) = some (-9007199254740992) ∧
    assess (-9007199254740992) (some (-9007199254740992, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1280
example : eval .add (-9007199254740992) (-9007199254740993) = some (-18014398509481985) ∧
    assess (-18014398509481985) (some (-18014398509481985, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1281
example : eval .sub (-9007199254740992) (-9007199254740993) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1284
example : eval .rem (-9007199254740992) (-9007199254740993) = some (-9007199254740992) ∧
    assess (-9007199254740992) (some (-9007199254740992, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1285
example : eval .add (-9007199254740992) (-9007199254740992) = some (-18014398509481984) ∧
    assess (-18014398509481984) (some (-18014398509481984, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1286
example : eval .sub (-9007199254740992) (-9007199254740992) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1288
example : eval .div (-9007199254740992) (-9007199254740992) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1289
example : eval .rem (-9007199254740992) (-9007199254740992) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1290
example : eval .add (-9007199254740992) (-3) = some (-9007199254740995) ∧
    assess (-9007199254740995) (some (-9007199254740995, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1291
example : eval .sub (-9007199254740992) (-3) = some (-9007199254740989) ∧
    assess (-9007199254740989) (some (-9007199254740989, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1292
example : eval .mul (-9007199254740992) (-3) = some (27021597764222976) ∧
    assess (27021597764222976) (some (27021597764222976, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1294
example : eval .rem (-9007199254740992) (-3) = some (-2) ∧
    assess (-2) (some (-2, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1295
example : eval .add (-9007199254740992) (-1) = some (-9007199254740993) ∧
    assess (-9007199254740993) (some (-9007199254740993, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1296
example : eval .sub (-9007199254740992) (-1) = some (-9007199254740991) ∧
    assess (-9007199254740991) (some (-9007199254740991, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1297
example : eval .mul (-9007199254740992) (-1) = some (9007199254740992) ∧
    assess (9007199254740992) (some (9007199254740992, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1298
example : eval .div (-9007199254740992) (-1) = some (9007199254740992) ∧
    assess (9007199254740992) (some (9007199254740992, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1299
example : eval .rem (-9007199254740992) (-1) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1300
example : eval .add (-9007199254740992) (0) = some (-9007199254740992) ∧
    assess (-9007199254740992) (some (-9007199254740992, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1301
example : eval .sub (-9007199254740992) (0) = some (-9007199254740992) ∧
    assess (-9007199254740992) (some (-9007199254740992, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1302
example : eval .mul (-9007199254740992) (0) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1305
example : eval .add (-9007199254740992) (1) = some (-9007199254740991) ∧
    assess (-9007199254740991) (some (-9007199254740991, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1306
example : eval .sub (-9007199254740992) (1) = some (-9007199254740993) ∧
    assess (-9007199254740993) (some (-9007199254740993, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1307
example : eval .mul (-9007199254740992) (1) = some (-9007199254740992) ∧
    assess (-9007199254740992) (some (-9007199254740992, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1308
example : eval .div (-9007199254740992) (1) = some (-9007199254740992) ∧
    assess (-9007199254740992) (some (-9007199254740992, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1309
example : eval .rem (-9007199254740992) (1) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1310
example : eval .add (-9007199254740992) (2) = some (-9007199254740990) ∧
    assess (-9007199254740990) (some (-9007199254740990, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1311
example : eval .sub (-9007199254740992) (2) = some (-9007199254740994) ∧
    assess (-9007199254740994) (some (-9007199254740994, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1312
example : eval .mul (-9007199254740992) (2) = some (-18014398509481984) ∧
    assess (-18014398509481984) (some (-18014398509481984, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1313
example : eval .div (-9007199254740992) (2) = some (-4503599627370496) ∧
    assess (-4503599627370496) (some (-4503599627370496, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1314
example : eval .rem (-9007199254740992) (2) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1315
example : eval .add (-9007199254740992) (3) = some (-9007199254740989) ∧
    assess (-9007199254740989) (some (-9007199254740989, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1316
example : eval .sub (-9007199254740992) (3) = some (-9007199254740995) ∧
    assess (-9007199254740995) (some (-9007199254740995, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1317
example : eval .mul (-9007199254740992) (3) = some (-27021597764222976) ∧
    assess (-27021597764222976) (some (-27021597764222976, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1319
example : eval .rem (-9007199254740992) (3) = some (-2) ∧
    assess (-2) (some (-2, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1320
example : eval .add (-9007199254740992) (9007199254740992) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1321
example : eval .sub (-9007199254740992) (9007199254740992) = some (-18014398509481984) ∧
    assess (-18014398509481984) (some (-18014398509481984, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1323
example : eval .div (-9007199254740992) (9007199254740992) = some (-1) ∧
    assess (-1) (some (-1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1324
example : eval .rem (-9007199254740992) (9007199254740992) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1325
example : eval .add (-9007199254740992) (9007199254740993) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1326
example : eval .sub (-9007199254740992) (9007199254740993) = some (-18014398509481985) ∧
    assess (-18014398509481985) (some (-18014398509481985, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1329
example : eval .rem (-9007199254740992) (9007199254740993) = some (-9007199254740992) ∧
    assess (-9007199254740992) (some (-9007199254740992, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1330
example : eval .add (-9007199254740992) (9223372036854775807) = some (9214364837600034815) ∧
    assess (9214364837600034815) (some (9214364837600034815, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1334
example : eval .rem (-9007199254740992) (9223372036854775807) = some (-9007199254740992) ∧
    assess (-9007199254740992) (some (-9007199254740992, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1335
example : eval .add (-9007199254740992) (9223372036854775808) = some (9214364837600034816) ∧
    assess (9214364837600034816) none = .refused := by decide +kernel

-- literal record 1339
example : eval .rem (-9007199254740992) (9223372036854775808) = some (-9007199254740992) ∧
    assess (-9007199254740992) none = .refused := by decide +kernel

-- literal record 1340
example : eval .add (-9007199254740992) (9223372036854775809) = some (9214364837600034817) ∧
    assess (9214364837600034817) none = .refused := by decide +kernel

-- literal record 1344
example : eval .rem (-9007199254740992) (9223372036854775809) = some (-9007199254740992) ∧
    assess (-9007199254740992) none = .refused := by decide +kernel

-- literal record 1345
example : eval .add (-9007199254740992) (18446744073709551615) = some (18437736874454810623) ∧
    assess (18437736874454810623) none = .refused := by decide +kernel

-- literal record 1349
example : eval .rem (-9007199254740992) (18446744073709551615) = some (-9007199254740992) ∧
    assess (-9007199254740992) none = .refused := by decide +kernel

-- literal record 1351
example : eval .sub (-3) (-9223372036854775808) = some (9223372036854775805) ∧
    assess (9223372036854775805) (some (9223372036854775805, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1354
example : eval .rem (-3) (-9223372036854775808) = some (-3) ∧
    assess (-3) (some (-3, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1355
example : eval .add (-3) (-9007199254740993) = some (-9007199254740996) ∧
    assess (-9007199254740996) (some (-9007199254740996, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1356
example : eval .sub (-3) (-9007199254740993) = some (9007199254740990) ∧
    assess (9007199254740990) (some (9007199254740990, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1357
example : eval .mul (-3) (-9007199254740993) = some (27021597764222979) ∧
    assess (27021597764222979) (some (27021597764222979, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1359
example : eval .rem (-3) (-9007199254740993) = some (-3) ∧
    assess (-3) (some (-3, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1360
example : eval .add (-3) (-9007199254740992) = some (-9007199254740995) ∧
    assess (-9007199254740995) (some (-9007199254740995, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1361
example : eval .sub (-3) (-9007199254740992) = some (9007199254740989) ∧
    assess (9007199254740989) (some (9007199254740989, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1362
example : eval .mul (-3) (-9007199254740992) = some (27021597764222976) ∧
    assess (27021597764222976) (some (27021597764222976, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1364
example : eval .rem (-3) (-9007199254740992) = some (-3) ∧
    assess (-3) (some (-3, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1365
example : eval .add (-3) (-3) = some (-6) ∧
    assess (-6) (some (-6, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1366
example : eval .sub (-3) (-3) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1367
example : eval .mul (-3) (-3) = some (9) ∧
    assess (9) (some (9, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1368
example : eval .div (-3) (-3) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1369
example : eval .rem (-3) (-3) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1370
example : eval .add (-3) (-1) = some (-4) ∧
    assess (-4) (some (-4, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1371
example : eval .sub (-3) (-1) = some (-2) ∧
    assess (-2) (some (-2, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1372
example : eval .mul (-3) (-1) = some (3) ∧
    assess (3) (some (3, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1373
example : eval .div (-3) (-1) = some (3) ∧
    assess (3) (some (3, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1374
example : eval .rem (-3) (-1) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1375
example : eval .add (-3) (0) = some (-3) ∧
    assess (-3) (some (-3, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1376
example : eval .sub (-3) (0) = some (-3) ∧
    assess (-3) (some (-3, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1377
example : eval .mul (-3) (0) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1380
example : eval .add (-3) (1) = some (-2) ∧
    assess (-2) (some (-2, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1381
example : eval .sub (-3) (1) = some (-4) ∧
    assess (-4) (some (-4, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1382
example : eval .mul (-3) (1) = some (-3) ∧
    assess (-3) (some (-3, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1383
example : eval .div (-3) (1) = some (-3) ∧
    assess (-3) (some (-3, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1384
example : eval .rem (-3) (1) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1385
example : eval .add (-3) (2) = some (-1) ∧
    assess (-1) (some (-1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1386
example : eval .sub (-3) (2) = some (-5) ∧
    assess (-5) (some (-5, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1387
example : eval .mul (-3) (2) = some (-6) ∧
    assess (-6) (some (-6, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1389
example : eval .rem (-3) (2) = some (-1) ∧
    assess (-1) (some (-1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1390
example : eval .add (-3) (3) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1391
example : eval .sub (-3) (3) = some (-6) ∧
    assess (-6) (some (-6, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1392
example : eval .mul (-3) (3) = some (-9) ∧
    assess (-9) (some (-9, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1393
example : eval .div (-3) (3) = some (-1) ∧
    assess (-1) (some (-1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1394
example : eval .rem (-3) (3) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1395
example : eval .add (-3) (9007199254740992) = some (9007199254740989) ∧
    assess (9007199254740989) (some (9007199254740989, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1396
example : eval .sub (-3) (9007199254740992) = some (-9007199254740995) ∧
    assess (-9007199254740995) (some (-9007199254740995, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1397
example : eval .mul (-3) (9007199254740992) = some (-27021597764222976) ∧
    assess (-27021597764222976) (some (-27021597764222976, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1399
example : eval .rem (-3) (9007199254740992) = some (-3) ∧
    assess (-3) (some (-3, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1400
example : eval .add (-3) (9007199254740993) = some (9007199254740990) ∧
    assess (9007199254740990) (some (9007199254740990, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1401
example : eval .sub (-3) (9007199254740993) = some (-9007199254740996) ∧
    assess (-9007199254740996) (some (-9007199254740996, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1402
example : eval .mul (-3) (9007199254740993) = some (-27021597764222979) ∧
    assess (-27021597764222979) (some (-27021597764222979, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1404
example : eval .rem (-3) (9007199254740993) = some (-3) ∧
    assess (-3) (some (-3, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1405
example : eval .add (-3) (9223372036854775807) = some (9223372036854775804) ∧
    assess (9223372036854775804) (some (9223372036854775804, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1409
example : eval .rem (-3) (9223372036854775807) = some (-3) ∧
    assess (-3) (some (-3, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1410
example : eval .add (-3) (9223372036854775808) = some (9223372036854775805) ∧
    assess (9223372036854775805) none = .refused := by decide +kernel

-- literal record 1414
example : eval .rem (-3) (9223372036854775808) = some (-3) ∧
    assess (-3) none = .refused := by decide +kernel

-- literal record 1415
example : eval .add (-3) (9223372036854775809) = some (9223372036854775806) ∧
    assess (9223372036854775806) none = .refused := by decide +kernel

-- literal record 1419
example : eval .rem (-3) (9223372036854775809) = some (-3) ∧
    assess (-3) none = .refused := by decide +kernel

-- literal record 1420
example : eval .add (-3) (18446744073709551615) = some (18446744073709551612) ∧
    assess (18446744073709551612) none = .refused := by decide +kernel

-- literal record 1424
example : eval .rem (-3) (18446744073709551615) = some (-3) ∧
    assess (-3) none = .refused := by decide +kernel

-- literal record 1426
example : eval .sub (-1) (-9223372036854775808) = some (9223372036854775807) ∧
    assess (9223372036854775807) (some (9223372036854775807, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1427
example : eval .mul (-1) (-9223372036854775808) = some (9223372036854775808) ∧
    assess (9223372036854775808) none = .refused := by decide +kernel

-- literal record 1429
example : eval .rem (-1) (-9223372036854775808) = some (-1) ∧
    assess (-1) (some (-1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1430
example : eval .add (-1) (-9007199254740993) = some (-9007199254740994) ∧
    assess (-9007199254740994) (some (-9007199254740994, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1431
example : eval .sub (-1) (-9007199254740993) = some (9007199254740992) ∧
    assess (9007199254740992) (some (9007199254740992, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1432
example : eval .mul (-1) (-9007199254740993) = some (9007199254740993) ∧
    assess (9007199254740993) (some (9007199254740993, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1434
example : eval .rem (-1) (-9007199254740993) = some (-1) ∧
    assess (-1) (some (-1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1435
example : eval .add (-1) (-9007199254740992) = some (-9007199254740993) ∧
    assess (-9007199254740993) (some (-9007199254740993, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1436
example : eval .sub (-1) (-9007199254740992) = some (9007199254740991) ∧
    assess (9007199254740991) (some (9007199254740991, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1437
example : eval .mul (-1) (-9007199254740992) = some (9007199254740992) ∧
    assess (9007199254740992) (some (9007199254740992, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1439
example : eval .rem (-1) (-9007199254740992) = some (-1) ∧
    assess (-1) (some (-1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1440
example : eval .add (-1) (-3) = some (-4) ∧
    assess (-4) (some (-4, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1441
example : eval .sub (-1) (-3) = some (2) ∧
    assess (2) (some (2, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1442
example : eval .mul (-1) (-3) = some (3) ∧
    assess (3) (some (3, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1444
example : eval .rem (-1) (-3) = some (-1) ∧
    assess (-1) (some (-1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1445
example : eval .add (-1) (-1) = some (-2) ∧
    assess (-2) (some (-2, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1446
example : eval .sub (-1) (-1) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1447
example : eval .mul (-1) (-1) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1448
example : eval .div (-1) (-1) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1449
example : eval .rem (-1) (-1) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1450
example : eval .add (-1) (0) = some (-1) ∧
    assess (-1) (some (-1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1451
example : eval .sub (-1) (0) = some (-1) ∧
    assess (-1) (some (-1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1452
example : eval .mul (-1) (0) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1455
example : eval .add (-1) (1) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1456
example : eval .sub (-1) (1) = some (-2) ∧
    assess (-2) (some (-2, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1457
example : eval .mul (-1) (1) = some (-1) ∧
    assess (-1) (some (-1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1458
example : eval .div (-1) (1) = some (-1) ∧
    assess (-1) (some (-1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1459
example : eval .rem (-1) (1) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1460
example : eval .add (-1) (2) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1461
example : eval .sub (-1) (2) = some (-3) ∧
    assess (-3) (some (-3, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1462
example : eval .mul (-1) (2) = some (-2) ∧
    assess (-2) (some (-2, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1464
example : eval .rem (-1) (2) = some (-1) ∧
    assess (-1) (some (-1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1465
example : eval .add (-1) (3) = some (2) ∧
    assess (2) (some (2, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1466
example : eval .sub (-1) (3) = some (-4) ∧
    assess (-4) (some (-4, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1467
example : eval .mul (-1) (3) = some (-3) ∧
    assess (-3) (some (-3, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1469
example : eval .rem (-1) (3) = some (-1) ∧
    assess (-1) (some (-1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1470
example : eval .add (-1) (9007199254740992) = some (9007199254740991) ∧
    assess (9007199254740991) (some (9007199254740991, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1471
example : eval .sub (-1) (9007199254740992) = some (-9007199254740993) ∧
    assess (-9007199254740993) (some (-9007199254740993, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1472
example : eval .mul (-1) (9007199254740992) = some (-9007199254740992) ∧
    assess (-9007199254740992) (some (-9007199254740992, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1474
example : eval .rem (-1) (9007199254740992) = some (-1) ∧
    assess (-1) (some (-1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1475
example : eval .add (-1) (9007199254740993) = some (9007199254740992) ∧
    assess (9007199254740992) (some (9007199254740992, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1476
example : eval .sub (-1) (9007199254740993) = some (-9007199254740994) ∧
    assess (-9007199254740994) (some (-9007199254740994, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1477
example : eval .mul (-1) (9007199254740993) = some (-9007199254740993) ∧
    assess (-9007199254740993) (some (-9007199254740993, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1479
example : eval .rem (-1) (9007199254740993) = some (-1) ∧
    assess (-1) (some (-1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1480
example : eval .add (-1) (9223372036854775807) = some (9223372036854775806) ∧
    assess (9223372036854775806) (some (9223372036854775806, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1481
example : eval .sub (-1) (9223372036854775807) = some (-9223372036854775808) ∧
    assess (-9223372036854775808) (some (-9223372036854775808, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1482
example : eval .mul (-1) (9223372036854775807) = some (-9223372036854775807) ∧
    assess (-9223372036854775807) (some (-9223372036854775807, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1484
example : eval .rem (-1) (9223372036854775807) = some (-1) ∧
    assess (-1) (some (-1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1485
example : eval .add (-1) (9223372036854775808) = some (9223372036854775807) ∧
    assess (9223372036854775807) none = .refused := by decide +kernel

-- literal record 1487
example : eval .mul (-1) (9223372036854775808) = some (-9223372036854775808) ∧
    assess (-9223372036854775808) none = .refused := by decide +kernel

-- literal record 1489
example : eval .rem (-1) (9223372036854775808) = some (-1) ∧
    assess (-1) none = .refused := by decide +kernel

-- literal record 1490
example : eval .add (-1) (9223372036854775809) = some (9223372036854775808) ∧
    assess (9223372036854775808) none = .refused := by decide +kernel

-- literal record 1494
example : eval .rem (-1) (9223372036854775809) = some (-1) ∧
    assess (-1) none = .refused := by decide +kernel

-- literal record 1495
example : eval .add (-1) (18446744073709551615) = some (18446744073709551614) ∧
    assess (18446744073709551614) none = .refused := by decide +kernel

-- literal record 1499
example : eval .rem (-1) (18446744073709551615) = some (-1) ∧
    assess (-1) none = .refused := by decide +kernel

-- literal record 1500
example : eval .add (0) (-9223372036854775808) = some (-9223372036854775808) ∧
    assess (-9223372036854775808) (some (-9223372036854775808, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1501
example : eval .sub (0) (-9223372036854775808) = some (9223372036854775808) ∧
    assess (9223372036854775808) none = .refused := by decide +kernel

-- literal record 1502
example : eval .mul (0) (-9223372036854775808) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1503
example : eval .div (0) (-9223372036854775808) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1504
example : eval .rem (0) (-9223372036854775808) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1505
example : eval .add (0) (-9007199254740993) = some (-9007199254740993) ∧
    assess (-9007199254740993) (some (-9007199254740993, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1506
example : eval .sub (0) (-9007199254740993) = some (9007199254740993) ∧
    assess (9007199254740993) (some (9007199254740993, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1507
example : eval .mul (0) (-9007199254740993) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1508
example : eval .div (0) (-9007199254740993) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1509
example : eval .rem (0) (-9007199254740993) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1510
example : eval .add (0) (-9007199254740992) = some (-9007199254740992) ∧
    assess (-9007199254740992) (some (-9007199254740992, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1511
example : eval .sub (0) (-9007199254740992) = some (9007199254740992) ∧
    assess (9007199254740992) (some (9007199254740992, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1512
example : eval .mul (0) (-9007199254740992) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1513
example : eval .div (0) (-9007199254740992) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1514
example : eval .rem (0) (-9007199254740992) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1515
example : eval .add (0) (-3) = some (-3) ∧
    assess (-3) (some (-3, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1516
example : eval .sub (0) (-3) = some (3) ∧
    assess (3) (some (3, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1517
example : eval .mul (0) (-3) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1518
example : eval .div (0) (-3) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1519
example : eval .rem (0) (-3) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1520
example : eval .add (0) (-1) = some (-1) ∧
    assess (-1) (some (-1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1521
example : eval .sub (0) (-1) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1522
example : eval .mul (0) (-1) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1523
example : eval .div (0) (-1) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1524
example : eval .rem (0) (-1) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1525
example : eval .add (0) (0) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1526
example : eval .sub (0) (0) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1527
example : eval .mul (0) (0) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1530
example : eval .add (0) (1) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1531
example : eval .sub (0) (1) = some (-1) ∧
    assess (-1) (some (-1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1532
example : eval .mul (0) (1) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1533
example : eval .div (0) (1) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1534
example : eval .rem (0) (1) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1535
example : eval .add (0) (2) = some (2) ∧
    assess (2) (some (2, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1536
example : eval .sub (0) (2) = some (-2) ∧
    assess (-2) (some (-2, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1537
example : eval .mul (0) (2) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1538
example : eval .div (0) (2) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1539
example : eval .rem (0) (2) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1540
example : eval .add (0) (3) = some (3) ∧
    assess (3) (some (3, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1541
example : eval .sub (0) (3) = some (-3) ∧
    assess (-3) (some (-3, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1542
example : eval .mul (0) (3) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1543
example : eval .div (0) (3) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1544
example : eval .rem (0) (3) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1545
example : eval .add (0) (9007199254740992) = some (9007199254740992) ∧
    assess (9007199254740992) (some (9007199254740992, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1546
example : eval .sub (0) (9007199254740992) = some (-9007199254740992) ∧
    assess (-9007199254740992) (some (-9007199254740992, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1547
example : eval .mul (0) (9007199254740992) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1548
example : eval .div (0) (9007199254740992) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1549
example : eval .rem (0) (9007199254740992) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1550
example : eval .add (0) (9007199254740993) = some (9007199254740993) ∧
    assess (9007199254740993) (some (9007199254740993, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1551
example : eval .sub (0) (9007199254740993) = some (-9007199254740993) ∧
    assess (-9007199254740993) (some (-9007199254740993, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1552
example : eval .mul (0) (9007199254740993) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1553
example : eval .div (0) (9007199254740993) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1554
example : eval .rem (0) (9007199254740993) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1555
example : eval .add (0) (9223372036854775807) = some (9223372036854775807) ∧
    assess (9223372036854775807) (some (9223372036854775807, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1556
example : eval .sub (0) (9223372036854775807) = some (-9223372036854775807) ∧
    assess (-9223372036854775807) (some (-9223372036854775807, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1557
example : eval .mul (0) (9223372036854775807) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1558
example : eval .div (0) (9223372036854775807) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1559
example : eval .rem (0) (9223372036854775807) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1560
example : eval .add (0) (9223372036854775808) = some (9223372036854775808) ∧
    assess (9223372036854775808) none = .refused := by decide +kernel

-- literal record 1561
example : eval .sub (0) (9223372036854775808) = some (-9223372036854775808) ∧
    assess (-9223372036854775808) none = .refused := by decide +kernel

-- literal record 1562
example : eval .mul (0) (9223372036854775808) = some (0) ∧
    assess (0) none = .refused := by decide +kernel

-- literal record 1563
example : eval .div (0) (9223372036854775808) = some (0) ∧
    assess (0) none = .refused := by decide +kernel

-- literal record 1564
example : eval .rem (0) (9223372036854775808) = some (0) ∧
    assess (0) none = .refused := by decide +kernel

-- literal record 1565
example : eval .add (0) (9223372036854775809) = some (9223372036854775809) ∧
    assess (9223372036854775809) none = .refused := by decide +kernel

-- literal record 1567
example : eval .mul (0) (9223372036854775809) = some (0) ∧
    assess (0) none = .refused := by decide +kernel

-- literal record 1568
example : eval .div (0) (9223372036854775809) = some (0) ∧
    assess (0) none = .refused := by decide +kernel

-- literal record 1569
example : eval .rem (0) (9223372036854775809) = some (0) ∧
    assess (0) none = .refused := by decide +kernel

-- literal record 1570
example : eval .add (0) (18446744073709551615) = some (18446744073709551615) ∧
    assess (18446744073709551615) none = .refused := by decide +kernel

-- literal record 1572
example : eval .mul (0) (18446744073709551615) = some (0) ∧
    assess (0) none = .refused := by decide +kernel

-- literal record 1573
example : eval .div (0) (18446744073709551615) = some (0) ∧
    assess (0) none = .refused := by decide +kernel

-- literal record 1574
example : eval .rem (0) (18446744073709551615) = some (0) ∧
    assess (0) none = .refused := by decide +kernel

-- literal record 1575
example : eval .add (1) (-9223372036854775808) = some (-9223372036854775807) ∧
    assess (-9223372036854775807) (some (-9223372036854775807, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1576
example : eval .sub (1) (-9223372036854775808) = some (9223372036854775809) ∧
    assess (9223372036854775809) none = .refused := by decide +kernel

-- literal record 1577
example : eval .mul (1) (-9223372036854775808) = some (-9223372036854775808) ∧
    assess (-9223372036854775808) (some (-9223372036854775808, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1579
example : eval .rem (1) (-9223372036854775808) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1580
example : eval .add (1) (-9007199254740993) = some (-9007199254740992) ∧
    assess (-9007199254740992) (some (-9007199254740992, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1581
example : eval .sub (1) (-9007199254740993) = some (9007199254740994) ∧
    assess (9007199254740994) (some (9007199254740994, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1582
example : eval .mul (1) (-9007199254740993) = some (-9007199254740993) ∧
    assess (-9007199254740993) (some (-9007199254740993, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1584
example : eval .rem (1) (-9007199254740993) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1585
example : eval .add (1) (-9007199254740992) = some (-9007199254740991) ∧
    assess (-9007199254740991) (some (-9007199254740991, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1586
example : eval .sub (1) (-9007199254740992) = some (9007199254740993) ∧
    assess (9007199254740993) (some (9007199254740993, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1587
example : eval .mul (1) (-9007199254740992) = some (-9007199254740992) ∧
    assess (-9007199254740992) (some (-9007199254740992, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1589
example : eval .rem (1) (-9007199254740992) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1590
example : eval .add (1) (-3) = some (-2) ∧
    assess (-2) (some (-2, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1591
example : eval .sub (1) (-3) = some (4) ∧
    assess (4) (some (4, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1592
example : eval .mul (1) (-3) = some (-3) ∧
    assess (-3) (some (-3, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1594
example : eval .rem (1) (-3) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1595
example : eval .add (1) (-1) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1596
example : eval .sub (1) (-1) = some (2) ∧
    assess (2) (some (2, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1597
example : eval .mul (1) (-1) = some (-1) ∧
    assess (-1) (some (-1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1598
example : eval .div (1) (-1) = some (-1) ∧
    assess (-1) (some (-1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1599
example : eval .rem (1) (-1) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1600
example : eval .add (1) (0) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1601
example : eval .sub (1) (0) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1602
example : eval .mul (1) (0) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1605
example : eval .add (1) (1) = some (2) ∧
    assess (2) (some (2, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1606
example : eval .sub (1) (1) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1607
example : eval .mul (1) (1) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1608
example : eval .div (1) (1) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1609
example : eval .rem (1) (1) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1610
example : eval .add (1) (2) = some (3) ∧
    assess (3) (some (3, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1611
example : eval .sub (1) (2) = some (-1) ∧
    assess (-1) (some (-1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1612
example : eval .mul (1) (2) = some (2) ∧
    assess (2) (some (2, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1614
example : eval .rem (1) (2) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1615
example : eval .add (1) (3) = some (4) ∧
    assess (4) (some (4, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1616
example : eval .sub (1) (3) = some (-2) ∧
    assess (-2) (some (-2, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1617
example : eval .mul (1) (3) = some (3) ∧
    assess (3) (some (3, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1619
example : eval .rem (1) (3) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1620
example : eval .add (1) (9007199254740992) = some (9007199254740993) ∧
    assess (9007199254740993) (some (9007199254740993, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1621
example : eval .sub (1) (9007199254740992) = some (-9007199254740991) ∧
    assess (-9007199254740991) (some (-9007199254740991, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1622
example : eval .mul (1) (9007199254740992) = some (9007199254740992) ∧
    assess (9007199254740992) (some (9007199254740992, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1624
example : eval .rem (1) (9007199254740992) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1625
example : eval .add (1) (9007199254740993) = some (9007199254740994) ∧
    assess (9007199254740994) (some (9007199254740994, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1626
example : eval .sub (1) (9007199254740993) = some (-9007199254740992) ∧
    assess (-9007199254740992) (some (-9007199254740992, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1627
example : eval .mul (1) (9007199254740993) = some (9007199254740993) ∧
    assess (9007199254740993) (some (9007199254740993, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1629
example : eval .rem (1) (9007199254740993) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1630
example : eval .add (1) (9223372036854775807) = some (9223372036854775808) ∧
    assess (9223372036854775808) none = .refused := by decide +kernel

-- literal record 1631
example : eval .sub (1) (9223372036854775807) = some (-9223372036854775806) ∧
    assess (-9223372036854775806) (some (-9223372036854775806, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1632
example : eval .mul (1) (9223372036854775807) = some (9223372036854775807) ∧
    assess (9223372036854775807) (some (9223372036854775807, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1634
example : eval .rem (1) (9223372036854775807) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1635
example : eval .add (1) (9223372036854775808) = some (9223372036854775809) ∧
    assess (9223372036854775809) none = .refused := by decide +kernel

-- literal record 1636
example : eval .sub (1) (9223372036854775808) = some (-9223372036854775807) ∧
    assess (-9223372036854775807) none = .refused := by decide +kernel

-- literal record 1637
example : eval .mul (1) (9223372036854775808) = some (9223372036854775808) ∧
    assess (9223372036854775808) none = .refused := by decide +kernel

-- literal record 1639
example : eval .rem (1) (9223372036854775808) = some (1) ∧
    assess (1) none = .refused := by decide +kernel

-- literal record 1640
example : eval .add (1) (9223372036854775809) = some (9223372036854775810) ∧
    assess (9223372036854775810) none = .refused := by decide +kernel

-- literal record 1641
example : eval .sub (1) (9223372036854775809) = some (-9223372036854775808) ∧
    assess (-9223372036854775808) none = .refused := by decide +kernel

-- literal record 1642
example : eval .mul (1) (9223372036854775809) = some (9223372036854775809) ∧
    assess (9223372036854775809) none = .refused := by decide +kernel

-- literal record 1644
example : eval .rem (1) (9223372036854775809) = some (1) ∧
    assess (1) none = .refused := by decide +kernel

-- literal record 1647
example : eval .mul (1) (18446744073709551615) = some (18446744073709551615) ∧
    assess (18446744073709551615) none = .refused := by decide +kernel

-- literal record 1649
example : eval .rem (1) (18446744073709551615) = some (1) ∧
    assess (1) none = .refused := by decide +kernel

-- literal record 1650
example : eval .add (2) (-9223372036854775808) = some (-9223372036854775806) ∧
    assess (-9223372036854775806) (some (-9223372036854775806, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1651
example : eval .sub (2) (-9223372036854775808) = some (9223372036854775810) ∧
    assess (9223372036854775810) none = .refused := by decide +kernel

-- literal record 1654
example : eval .rem (2) (-9223372036854775808) = some (2) ∧
    assess (2) (some (2, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1655
example : eval .add (2) (-9007199254740993) = some (-9007199254740991) ∧
    assess (-9007199254740991) (some (-9007199254740991, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1656
example : eval .sub (2) (-9007199254740993) = some (9007199254740995) ∧
    assess (9007199254740995) (some (9007199254740995, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1657
example : eval .mul (2) (-9007199254740993) = some (-18014398509481986) ∧
    assess (-18014398509481986) (some (-18014398509481986, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1659
example : eval .rem (2) (-9007199254740993) = some (2) ∧
    assess (2) (some (2, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1660
example : eval .add (2) (-9007199254740992) = some (-9007199254740990) ∧
    assess (-9007199254740990) (some (-9007199254740990, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1661
example : eval .sub (2) (-9007199254740992) = some (9007199254740994) ∧
    assess (9007199254740994) (some (9007199254740994, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1662
example : eval .mul (2) (-9007199254740992) = some (-18014398509481984) ∧
    assess (-18014398509481984) (some (-18014398509481984, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1664
example : eval .rem (2) (-9007199254740992) = some (2) ∧
    assess (2) (some (2, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1665
example : eval .add (2) (-3) = some (-1) ∧
    assess (-1) (some (-1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1666
example : eval .sub (2) (-3) = some (5) ∧
    assess (5) (some (5, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1667
example : eval .mul (2) (-3) = some (-6) ∧
    assess (-6) (some (-6, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1669
example : eval .rem (2) (-3) = some (2) ∧
    assess (2) (some (2, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1670
example : eval .add (2) (-1) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1671
example : eval .sub (2) (-1) = some (3) ∧
    assess (3) (some (3, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1672
example : eval .mul (2) (-1) = some (-2) ∧
    assess (-2) (some (-2, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1673
example : eval .div (2) (-1) = some (-2) ∧
    assess (-2) (some (-2, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1674
example : eval .rem (2) (-1) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1675
example : eval .add (2) (0) = some (2) ∧
    assess (2) (some (2, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1676
example : eval .sub (2) (0) = some (2) ∧
    assess (2) (some (2, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1677
example : eval .mul (2) (0) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1680
example : eval .add (2) (1) = some (3) ∧
    assess (3) (some (3, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1681
example : eval .sub (2) (1) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1682
example : eval .mul (2) (1) = some (2) ∧
    assess (2) (some (2, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1683
example : eval .div (2) (1) = some (2) ∧
    assess (2) (some (2, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1684
example : eval .rem (2) (1) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1685
example : eval .add (2) (2) = some (4) ∧
    assess (4) (some (4, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1686
example : eval .sub (2) (2) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1687
example : eval .mul (2) (2) = some (4) ∧
    assess (4) (some (4, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1688
example : eval .div (2) (2) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1689
example : eval .rem (2) (2) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1690
example : eval .add (2) (3) = some (5) ∧
    assess (5) (some (5, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1691
example : eval .sub (2) (3) = some (-1) ∧
    assess (-1) (some (-1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1692
example : eval .mul (2) (3) = some (6) ∧
    assess (6) (some (6, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1694
example : eval .rem (2) (3) = some (2) ∧
    assess (2) (some (2, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1695
example : eval .add (2) (9007199254740992) = some (9007199254740994) ∧
    assess (9007199254740994) (some (9007199254740994, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1696
example : eval .sub (2) (9007199254740992) = some (-9007199254740990) ∧
    assess (-9007199254740990) (some (-9007199254740990, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1697
example : eval .mul (2) (9007199254740992) = some (18014398509481984) ∧
    assess (18014398509481984) (some (18014398509481984, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1699
example : eval .rem (2) (9007199254740992) = some (2) ∧
    assess (2) (some (2, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1700
example : eval .add (2) (9007199254740993) = some (9007199254740995) ∧
    assess (9007199254740995) (some (9007199254740995, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1701
example : eval .sub (2) (9007199254740993) = some (-9007199254740991) ∧
    assess (-9007199254740991) (some (-9007199254740991, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1702
example : eval .mul (2) (9007199254740993) = some (18014398509481986) ∧
    assess (18014398509481986) (some (18014398509481986, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1704
example : eval .rem (2) (9007199254740993) = some (2) ∧
    assess (2) (some (2, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1705
example : eval .add (2) (9223372036854775807) = some (9223372036854775809) ∧
    assess (9223372036854775809) none = .refused := by decide +kernel

-- literal record 1706
example : eval .sub (2) (9223372036854775807) = some (-9223372036854775805) ∧
    assess (-9223372036854775805) (some (-9223372036854775805, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1707
example : eval .mul (2) (9223372036854775807) = some (18446744073709551614) ∧
    assess (18446744073709551614) none = .refused := by decide +kernel

-- literal record 1709
example : eval .rem (2) (9223372036854775807) = some (2) ∧
    assess (2) (some (2, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1710
example : eval .add (2) (9223372036854775808) = some (9223372036854775810) ∧
    assess (9223372036854775810) none = .refused := by decide +kernel

-- literal record 1711
example : eval .sub (2) (9223372036854775808) = some (-9223372036854775806) ∧
    assess (-9223372036854775806) none = .refused := by decide +kernel

-- literal record 1714
example : eval .rem (2) (9223372036854775808) = some (2) ∧
    assess (2) none = .refused := by decide +kernel

-- literal record 1715
example : eval .add (2) (9223372036854775809) = some (9223372036854775811) ∧
    assess (9223372036854775811) none = .refused := by decide +kernel

-- literal record 1716
example : eval .sub (2) (9223372036854775809) = some (-9223372036854775807) ∧
    assess (-9223372036854775807) none = .refused := by decide +kernel

-- literal record 1719
example : eval .rem (2) (9223372036854775809) = some (2) ∧
    assess (2) none = .refused := by decide +kernel

-- literal record 1724
example : eval .rem (2) (18446744073709551615) = some (2) ∧
    assess (2) none = .refused := by decide +kernel

-- literal record 1725
example : eval .add (3) (-9223372036854775808) = some (-9223372036854775805) ∧
    assess (-9223372036854775805) (some (-9223372036854775805, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1726
example : eval .sub (3) (-9223372036854775808) = some (9223372036854775811) ∧
    assess (9223372036854775811) none = .refused := by decide +kernel

-- literal record 1729
example : eval .rem (3) (-9223372036854775808) = some (3) ∧
    assess (3) (some (3, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1730
example : eval .add (3) (-9007199254740993) = some (-9007199254740990) ∧
    assess (-9007199254740990) (some (-9007199254740990, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1731
example : eval .sub (3) (-9007199254740993) = some (9007199254740996) ∧
    assess (9007199254740996) (some (9007199254740996, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1732
example : eval .mul (3) (-9007199254740993) = some (-27021597764222979) ∧
    assess (-27021597764222979) (some (-27021597764222979, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1734
example : eval .rem (3) (-9007199254740993) = some (3) ∧
    assess (3) (some (3, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1735
example : eval .add (3) (-9007199254740992) = some (-9007199254740989) ∧
    assess (-9007199254740989) (some (-9007199254740989, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1736
example : eval .sub (3) (-9007199254740992) = some (9007199254740995) ∧
    assess (9007199254740995) (some (9007199254740995, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1737
example : eval .mul (3) (-9007199254740992) = some (-27021597764222976) ∧
    assess (-27021597764222976) (some (-27021597764222976, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1739
example : eval .rem (3) (-9007199254740992) = some (3) ∧
    assess (3) (some (3, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1740
example : eval .add (3) (-3) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1741
example : eval .sub (3) (-3) = some (6) ∧
    assess (6) (some (6, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1742
example : eval .mul (3) (-3) = some (-9) ∧
    assess (-9) (some (-9, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1743
example : eval .div (3) (-3) = some (-1) ∧
    assess (-1) (some (-1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1744
example : eval .rem (3) (-3) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1745
example : eval .add (3) (-1) = some (2) ∧
    assess (2) (some (2, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1746
example : eval .sub (3) (-1) = some (4) ∧
    assess (4) (some (4, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1747
example : eval .mul (3) (-1) = some (-3) ∧
    assess (-3) (some (-3, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1748
example : eval .div (3) (-1) = some (-3) ∧
    assess (-3) (some (-3, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1749
example : eval .rem (3) (-1) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1750
example : eval .add (3) (0) = some (3) ∧
    assess (3) (some (3, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1751
example : eval .sub (3) (0) = some (3) ∧
    assess (3) (some (3, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1752
example : eval .mul (3) (0) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1755
example : eval .add (3) (1) = some (4) ∧
    assess (4) (some (4, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1756
example : eval .sub (3) (1) = some (2) ∧
    assess (2) (some (2, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1757
example : eval .mul (3) (1) = some (3) ∧
    assess (3) (some (3, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1758
example : eval .div (3) (1) = some (3) ∧
    assess (3) (some (3, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1759
example : eval .rem (3) (1) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1760
example : eval .add (3) (2) = some (5) ∧
    assess (5) (some (5, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1761
example : eval .sub (3) (2) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1762
example : eval .mul (3) (2) = some (6) ∧
    assess (6) (some (6, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1764
example : eval .rem (3) (2) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1765
example : eval .add (3) (3) = some (6) ∧
    assess (6) (some (6, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1766
example : eval .sub (3) (3) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1767
example : eval .mul (3) (3) = some (9) ∧
    assess (9) (some (9, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1768
example : eval .div (3) (3) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1769
example : eval .rem (3) (3) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1770
example : eval .add (3) (9007199254740992) = some (9007199254740995) ∧
    assess (9007199254740995) (some (9007199254740995, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1771
example : eval .sub (3) (9007199254740992) = some (-9007199254740989) ∧
    assess (-9007199254740989) (some (-9007199254740989, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1772
example : eval .mul (3) (9007199254740992) = some (27021597764222976) ∧
    assess (27021597764222976) (some (27021597764222976, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1774
example : eval .rem (3) (9007199254740992) = some (3) ∧
    assess (3) (some (3, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1775
example : eval .add (3) (9007199254740993) = some (9007199254740996) ∧
    assess (9007199254740996) (some (9007199254740996, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1776
example : eval .sub (3) (9007199254740993) = some (-9007199254740990) ∧
    assess (-9007199254740990) (some (-9007199254740990, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1777
example : eval .mul (3) (9007199254740993) = some (27021597764222979) ∧
    assess (27021597764222979) (some (27021597764222979, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1779
example : eval .rem (3) (9007199254740993) = some (3) ∧
    assess (3) (some (3, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1780
example : eval .add (3) (9223372036854775807) = some (9223372036854775810) ∧
    assess (9223372036854775810) none = .refused := by decide +kernel

-- literal record 1781
example : eval .sub (3) (9223372036854775807) = some (-9223372036854775804) ∧
    assess (-9223372036854775804) (some (-9223372036854775804, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1784
example : eval .rem (3) (9223372036854775807) = some (3) ∧
    assess (3) (some (3, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1785
example : eval .add (3) (9223372036854775808) = some (9223372036854775811) ∧
    assess (9223372036854775811) none = .refused := by decide +kernel

-- literal record 1786
example : eval .sub (3) (9223372036854775808) = some (-9223372036854775805) ∧
    assess (-9223372036854775805) none = .refused := by decide +kernel

-- literal record 1789
example : eval .rem (3) (9223372036854775808) = some (3) ∧
    assess (3) none = .refused := by decide +kernel

-- literal record 1790
example : eval .add (3) (9223372036854775809) = some (9223372036854775812) ∧
    assess (9223372036854775812) none = .refused := by decide +kernel

-- literal record 1791
example : eval .sub (3) (9223372036854775809) = some (-9223372036854775806) ∧
    assess (-9223372036854775806) none = .refused := by decide +kernel

-- literal record 1794
example : eval .rem (3) (9223372036854775809) = some (3) ∧
    assess (3) none = .refused := by decide +kernel

-- literal record 1799
example : eval .rem (3) (18446744073709551615) = some (3) ∧
    assess (3) none = .refused := by decide +kernel

-- literal record 1800
example : eval .add (9007199254740992) (-9223372036854775808) = some (-9214364837600034816) ∧
    assess (-9214364837600034816) (some (-9214364837600034816, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1801
example : eval .sub (9007199254740992) (-9223372036854775808) = some (9232379236109516800) ∧
    assess (9232379236109516800) none = .refused := by decide +kernel

-- literal record 1804
example : eval .rem (9007199254740992) (-9223372036854775808) = some (9007199254740992) ∧
    assess (9007199254740992) (some (9007199254740992, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1805
example : eval .add (9007199254740992) (-9007199254740993) = some (-1) ∧
    assess (-1) (some (-1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1806
example : eval .sub (9007199254740992) (-9007199254740993) = some (18014398509481985) ∧
    assess (18014398509481985) (some (18014398509481985, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1809
example : eval .rem (9007199254740992) (-9007199254740993) = some (9007199254740992) ∧
    assess (9007199254740992) (some (9007199254740992, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1810
example : eval .add (9007199254740992) (-9007199254740992) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1811
example : eval .sub (9007199254740992) (-9007199254740992) = some (18014398509481984) ∧
    assess (18014398509481984) (some (18014398509481984, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1813
example : eval .div (9007199254740992) (-9007199254740992) = some (-1) ∧
    assess (-1) (some (-1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1814
example : eval .rem (9007199254740992) (-9007199254740992) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1815
example : eval .add (9007199254740992) (-3) = some (9007199254740989) ∧
    assess (9007199254740989) (some (9007199254740989, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1816
example : eval .sub (9007199254740992) (-3) = some (9007199254740995) ∧
    assess (9007199254740995) (some (9007199254740995, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1817
example : eval .mul (9007199254740992) (-3) = some (-27021597764222976) ∧
    assess (-27021597764222976) (some (-27021597764222976, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1819
example : eval .rem (9007199254740992) (-3) = some (2) ∧
    assess (2) (some (2, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1820
example : eval .add (9007199254740992) (-1) = some (9007199254740991) ∧
    assess (9007199254740991) (some (9007199254740991, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1821
example : eval .sub (9007199254740992) (-1) = some (9007199254740993) ∧
    assess (9007199254740993) (some (9007199254740993, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1822
example : eval .mul (9007199254740992) (-1) = some (-9007199254740992) ∧
    assess (-9007199254740992) (some (-9007199254740992, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1823
example : eval .div (9007199254740992) (-1) = some (-9007199254740992) ∧
    assess (-9007199254740992) (some (-9007199254740992, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1824
example : eval .rem (9007199254740992) (-1) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1825
example : eval .add (9007199254740992) (0) = some (9007199254740992) ∧
    assess (9007199254740992) (some (9007199254740992, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1826
example : eval .sub (9007199254740992) (0) = some (9007199254740992) ∧
    assess (9007199254740992) (some (9007199254740992, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1827
example : eval .mul (9007199254740992) (0) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1830
example : eval .add (9007199254740992) (1) = some (9007199254740993) ∧
    assess (9007199254740993) (some (9007199254740993, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1831
example : eval .sub (9007199254740992) (1) = some (9007199254740991) ∧
    assess (9007199254740991) (some (9007199254740991, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1832
example : eval .mul (9007199254740992) (1) = some (9007199254740992) ∧
    assess (9007199254740992) (some (9007199254740992, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1833
example : eval .div (9007199254740992) (1) = some (9007199254740992) ∧
    assess (9007199254740992) (some (9007199254740992, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1834
example : eval .rem (9007199254740992) (1) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1835
example : eval .add (9007199254740992) (2) = some (9007199254740994) ∧
    assess (9007199254740994) (some (9007199254740994, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1836
example : eval .sub (9007199254740992) (2) = some (9007199254740990) ∧
    assess (9007199254740990) (some (9007199254740990, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1837
example : eval .mul (9007199254740992) (2) = some (18014398509481984) ∧
    assess (18014398509481984) (some (18014398509481984, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1838
example : eval .div (9007199254740992) (2) = some (4503599627370496) ∧
    assess (4503599627370496) (some (4503599627370496, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1839
example : eval .rem (9007199254740992) (2) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1840
example : eval .add (9007199254740992) (3) = some (9007199254740995) ∧
    assess (9007199254740995) (some (9007199254740995, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1841
example : eval .sub (9007199254740992) (3) = some (9007199254740989) ∧
    assess (9007199254740989) (some (9007199254740989, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1842
example : eval .mul (9007199254740992) (3) = some (27021597764222976) ∧
    assess (27021597764222976) (some (27021597764222976, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1844
example : eval .rem (9007199254740992) (3) = some (2) ∧
    assess (2) (some (2, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1845
example : eval .add (9007199254740992) (9007199254740992) = some (18014398509481984) ∧
    assess (18014398509481984) (some (18014398509481984, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1846
example : eval .sub (9007199254740992) (9007199254740992) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1848
example : eval .div (9007199254740992) (9007199254740992) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1849
example : eval .rem (9007199254740992) (9007199254740992) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1850
example : eval .add (9007199254740992) (9007199254740993) = some (18014398509481985) ∧
    assess (18014398509481985) (some (18014398509481985, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1851
example : eval .sub (9007199254740992) (9007199254740993) = some (-1) ∧
    assess (-1) (some (-1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1854
example : eval .rem (9007199254740992) (9007199254740993) = some (9007199254740992) ∧
    assess (9007199254740992) (some (9007199254740992, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1855
example : eval .add (9007199254740992) (9223372036854775807) = some (9232379236109516799) ∧
    assess (9232379236109516799) none = .refused := by decide +kernel

-- literal record 1856
example : eval .sub (9007199254740992) (9223372036854775807) = some (-9214364837600034815) ∧
    assess (-9214364837600034815) (some (-9214364837600034815, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1859
example : eval .rem (9007199254740992) (9223372036854775807) = some (9007199254740992) ∧
    assess (9007199254740992) (some (9007199254740992, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1860
example : eval .add (9007199254740992) (9223372036854775808) = some (9232379236109516800) ∧
    assess (9232379236109516800) none = .refused := by decide +kernel

-- literal record 1861
example : eval .sub (9007199254740992) (9223372036854775808) = some (-9214364837600034816) ∧
    assess (-9214364837600034816) none = .refused := by decide +kernel

-- literal record 1864
example : eval .rem (9007199254740992) (9223372036854775808) = some (9007199254740992) ∧
    assess (9007199254740992) none = .refused := by decide +kernel

-- literal record 1865
example : eval .add (9007199254740992) (9223372036854775809) = some (9232379236109516801) ∧
    assess (9232379236109516801) none = .refused := by decide +kernel

-- literal record 1866
example : eval .sub (9007199254740992) (9223372036854775809) = some (-9214364837600034817) ∧
    assess (-9214364837600034817) none = .refused := by decide +kernel

-- literal record 1869
example : eval .rem (9007199254740992) (9223372036854775809) = some (9007199254740992) ∧
    assess (9007199254740992) none = .refused := by decide +kernel

-- literal record 1874
example : eval .rem (9007199254740992) (18446744073709551615) = some (9007199254740992) ∧
    assess (9007199254740992) none = .refused := by decide +kernel

-- literal record 1875
example : eval .add (9007199254740993) (-9223372036854775808) = some (-9214364837600034815) ∧
    assess (-9214364837600034815) (some (-9214364837600034815, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1876
example : eval .sub (9007199254740993) (-9223372036854775808) = some (9232379236109516801) ∧
    assess (9232379236109516801) none = .refused := by decide +kernel

-- literal record 1879
example : eval .rem (9007199254740993) (-9223372036854775808) = some (9007199254740993) ∧
    assess (9007199254740993) (some (9007199254740993, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1880
example : eval .add (9007199254740993) (-9007199254740993) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1881
example : eval .sub (9007199254740993) (-9007199254740993) = some (18014398509481986) ∧
    assess (18014398509481986) (some (18014398509481986, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1883
example : eval .div (9007199254740993) (-9007199254740993) = some (-1) ∧
    assess (-1) (some (-1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1884
example : eval .rem (9007199254740993) (-9007199254740993) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1885
example : eval .add (9007199254740993) (-9007199254740992) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1886
example : eval .sub (9007199254740993) (-9007199254740992) = some (18014398509481985) ∧
    assess (18014398509481985) (some (18014398509481985, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1889
example : eval .rem (9007199254740993) (-9007199254740992) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1890
example : eval .add (9007199254740993) (-3) = some (9007199254740990) ∧
    assess (9007199254740990) (some (9007199254740990, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1891
example : eval .sub (9007199254740993) (-3) = some (9007199254740996) ∧
    assess (9007199254740996) (some (9007199254740996, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1892
example : eval .mul (9007199254740993) (-3) = some (-27021597764222979) ∧
    assess (-27021597764222979) (some (-27021597764222979, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1893
example : eval .div (9007199254740993) (-3) = some (-3002399751580331) ∧
    assess (-3002399751580331) (some (-3002399751580331, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1894
example : eval .rem (9007199254740993) (-3) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1895
example : eval .add (9007199254740993) (-1) = some (9007199254740992) ∧
    assess (9007199254740992) (some (9007199254740992, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1896
example : eval .sub (9007199254740993) (-1) = some (9007199254740994) ∧
    assess (9007199254740994) (some (9007199254740994, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1897
example : eval .mul (9007199254740993) (-1) = some (-9007199254740993) ∧
    assess (-9007199254740993) (some (-9007199254740993, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1898
example : eval .div (9007199254740993) (-1) = some (-9007199254740993) ∧
    assess (-9007199254740993) (some (-9007199254740993, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1899
example : eval .rem (9007199254740993) (-1) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1900
example : eval .add (9007199254740993) (0) = some (9007199254740993) ∧
    assess (9007199254740993) (some (9007199254740993, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1901
example : eval .sub (9007199254740993) (0) = some (9007199254740993) ∧
    assess (9007199254740993) (some (9007199254740993, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1902
example : eval .mul (9007199254740993) (0) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1905
example : eval .add (9007199254740993) (1) = some (9007199254740994) ∧
    assess (9007199254740994) (some (9007199254740994, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1906
example : eval .sub (9007199254740993) (1) = some (9007199254740992) ∧
    assess (9007199254740992) (some (9007199254740992, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1907
example : eval .mul (9007199254740993) (1) = some (9007199254740993) ∧
    assess (9007199254740993) (some (9007199254740993, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1908
example : eval .div (9007199254740993) (1) = some (9007199254740993) ∧
    assess (9007199254740993) (some (9007199254740993, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1909
example : eval .rem (9007199254740993) (1) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1910
example : eval .add (9007199254740993) (2) = some (9007199254740995) ∧
    assess (9007199254740995) (some (9007199254740995, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1911
example : eval .sub (9007199254740993) (2) = some (9007199254740991) ∧
    assess (9007199254740991) (some (9007199254740991, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1912
example : eval .mul (9007199254740993) (2) = some (18014398509481986) ∧
    assess (18014398509481986) (some (18014398509481986, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1914
example : eval .rem (9007199254740993) (2) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1915
example : eval .add (9007199254740993) (3) = some (9007199254740996) ∧
    assess (9007199254740996) (some (9007199254740996, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1916
example : eval .sub (9007199254740993) (3) = some (9007199254740990) ∧
    assess (9007199254740990) (some (9007199254740990, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1917
example : eval .mul (9007199254740993) (3) = some (27021597764222979) ∧
    assess (27021597764222979) (some (27021597764222979, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1918
example : eval .div (9007199254740993) (3) = some (3002399751580331) ∧
    assess (3002399751580331) (some (3002399751580331, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1919
example : eval .rem (9007199254740993) (3) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1920
example : eval .add (9007199254740993) (9007199254740992) = some (18014398509481985) ∧
    assess (18014398509481985) (some (18014398509481985, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1921
example : eval .sub (9007199254740993) (9007199254740992) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1924
example : eval .rem (9007199254740993) (9007199254740992) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1925
example : eval .add (9007199254740993) (9007199254740993) = some (18014398509481986) ∧
    assess (18014398509481986) (some (18014398509481986, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1926
example : eval .sub (9007199254740993) (9007199254740993) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1928
example : eval .div (9007199254740993) (9007199254740993) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1929
example : eval .rem (9007199254740993) (9007199254740993) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1930
example : eval .add (9007199254740993) (9223372036854775807) = some (9232379236109516800) ∧
    assess (9232379236109516800) none = .refused := by decide +kernel

-- literal record 1931
example : eval .sub (9007199254740993) (9223372036854775807) = some (-9214364837600034814) ∧
    assess (-9214364837600034814) (some (-9214364837600034814, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1934
example : eval .rem (9007199254740993) (9223372036854775807) = some (9007199254740993) ∧
    assess (9007199254740993) (some (9007199254740993, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1935
example : eval .add (9007199254740993) (9223372036854775808) = some (9232379236109516801) ∧
    assess (9232379236109516801) none = .refused := by decide +kernel

-- literal record 1936
example : eval .sub (9007199254740993) (9223372036854775808) = some (-9214364837600034815) ∧
    assess (-9214364837600034815) none = .refused := by decide +kernel

-- literal record 1939
example : eval .rem (9007199254740993) (9223372036854775808) = some (9007199254740993) ∧
    assess (9007199254740993) none = .refused := by decide +kernel

-- literal record 1940
example : eval .add (9007199254740993) (9223372036854775809) = some (9232379236109516802) ∧
    assess (9232379236109516802) none = .refused := by decide +kernel

-- literal record 1941
example : eval .sub (9007199254740993) (9223372036854775809) = some (-9214364837600034816) ∧
    assess (-9214364837600034816) none = .refused := by decide +kernel

-- literal record 1944
example : eval .rem (9007199254740993) (9223372036854775809) = some (9007199254740993) ∧
    assess (9007199254740993) none = .refused := by decide +kernel

-- literal record 1949
example : eval .rem (9007199254740993) (18446744073709551615) = some (9007199254740993) ∧
    assess (9007199254740993) none = .refused := by decide +kernel

-- literal record 1950
example : eval .add (9223372036854775807) (-9223372036854775808) = some (-1) ∧
    assess (-1) (some (-1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1951
example : eval .sub (9223372036854775807) (-9223372036854775808) = some (18446744073709551615) ∧
    assess (18446744073709551615) none = .refused := by decide +kernel

-- literal record 1954
example : eval .rem (9223372036854775807) (-9223372036854775808) = some (9223372036854775807) ∧
    assess (9223372036854775807) (some (9223372036854775807, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1955
example : eval .add (9223372036854775807) (-9007199254740993) = some (9214364837600034814) ∧
    assess (9214364837600034814) (some (9214364837600034814, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1956
example : eval .sub (9223372036854775807) (-9007199254740993) = some (9232379236109516800) ∧
    assess (9232379236109516800) none = .refused := by decide +kernel

-- literal record 1959
example : eval .rem (9223372036854775807) (-9007199254740993) = some (9007199254739968) ∧
    assess (9007199254739968) (some (9007199254739968, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1960
example : eval .add (9223372036854775807) (-9007199254740992) = some (9214364837600034815) ∧
    assess (9214364837600034815) (some (9214364837600034815, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1961
example : eval .sub (9223372036854775807) (-9007199254740992) = some (9232379236109516799) ∧
    assess (9232379236109516799) none = .refused := by decide +kernel

-- literal record 1964
example : eval .rem (9223372036854775807) (-9007199254740992) = some (9007199254740991) ∧
    assess (9007199254740991) (some (9007199254740991, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1965
example : eval .add (9223372036854775807) (-3) = some (9223372036854775804) ∧
    assess (9223372036854775804) (some (9223372036854775804, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1966
example : eval .sub (9223372036854775807) (-3) = some (9223372036854775810) ∧
    assess (9223372036854775810) none = .refused := by decide +kernel

-- literal record 1969
example : eval .rem (9223372036854775807) (-3) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1970
example : eval .add (9223372036854775807) (-1) = some (9223372036854775806) ∧
    assess (9223372036854775806) (some (9223372036854775806, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1971
example : eval .sub (9223372036854775807) (-1) = some (9223372036854775808) ∧
    assess (9223372036854775808) none = .refused := by decide +kernel

-- literal record 1972
example : eval .mul (9223372036854775807) (-1) = some (-9223372036854775807) ∧
    assess (-9223372036854775807) (some (-9223372036854775807, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1973
example : eval .div (9223372036854775807) (-1) = some (-9223372036854775807) ∧
    assess (-9223372036854775807) (some (-9223372036854775807, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1974
example : eval .rem (9223372036854775807) (-1) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1975
example : eval .add (9223372036854775807) (0) = some (9223372036854775807) ∧
    assess (9223372036854775807) (some (9223372036854775807, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1976
example : eval .sub (9223372036854775807) (0) = some (9223372036854775807) ∧
    assess (9223372036854775807) (some (9223372036854775807, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1977
example : eval .mul (9223372036854775807) (0) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1980
example : eval .add (9223372036854775807) (1) = some (9223372036854775808) ∧
    assess (9223372036854775808) none = .refused := by decide +kernel

-- literal record 1981
example : eval .sub (9223372036854775807) (1) = some (9223372036854775806) ∧
    assess (9223372036854775806) (some (9223372036854775806, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1982
example : eval .mul (9223372036854775807) (1) = some (9223372036854775807) ∧
    assess (9223372036854775807) (some (9223372036854775807, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1983
example : eval .div (9223372036854775807) (1) = some (9223372036854775807) ∧
    assess (9223372036854775807) (some (9223372036854775807, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1984
example : eval .rem (9223372036854775807) (1) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1985
example : eval .add (9223372036854775807) (2) = some (9223372036854775809) ∧
    assess (9223372036854775809) none = .refused := by decide +kernel

-- literal record 1986
example : eval .sub (9223372036854775807) (2) = some (9223372036854775805) ∧
    assess (9223372036854775805) (some (9223372036854775805, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1987
example : eval .mul (9223372036854775807) (2) = some (18446744073709551614) ∧
    assess (18446744073709551614) none = .refused := by decide +kernel

-- literal record 1989
example : eval .rem (9223372036854775807) (2) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1990
example : eval .add (9223372036854775807) (3) = some (9223372036854775810) ∧
    assess (9223372036854775810) none = .refused := by decide +kernel

-- literal record 1991
example : eval .sub (9223372036854775807) (3) = some (9223372036854775804) ∧
    assess (9223372036854775804) (some (9223372036854775804, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1994
example : eval .rem (9223372036854775807) (3) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1995
example : eval .add (9223372036854775807) (9007199254740992) = some (9232379236109516799) ∧
    assess (9232379236109516799) none = .refused := by decide +kernel

-- literal record 1996
example : eval .sub (9223372036854775807) (9007199254740992) = some (9214364837600034815) ∧
    assess (9214364837600034815) (some (9214364837600034815, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 1999
example : eval .rem (9223372036854775807) (9007199254740992) = some (9007199254740991) ∧
    assess (9007199254740991) (some (9007199254740991, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 2000
example : eval .add (9223372036854775807) (9007199254740993) = some (9232379236109516800) ∧
    assess (9232379236109516800) none = .refused := by decide +kernel

-- literal record 2001
example : eval .sub (9223372036854775807) (9007199254740993) = some (9214364837600034814) ∧
    assess (9214364837600034814) (some (9214364837600034814, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 2004
example : eval .rem (9223372036854775807) (9007199254740993) = some (9007199254739968) ∧
    assess (9007199254739968) (some (9007199254739968, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 2005
example : eval .add (9223372036854775807) (9223372036854775807) = some (18446744073709551614) ∧
    assess (18446744073709551614) none = .refused := by decide +kernel

-- literal record 2006
example : eval .sub (9223372036854775807) (9223372036854775807) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 2008
example : eval .div (9223372036854775807) (9223372036854775807) = some (1) ∧
    assess (1) (some (1, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 2009
example : eval .rem (9223372036854775807) (9223372036854775807) = some (0) ∧
    assess (0) (some (0, [true, false, false, true, false, true])) = .exact := by decide +kernel

-- literal record 2010
example : eval .add (9223372036854775807) (9223372036854775808) = some (18446744073709551615) ∧
    assess (18446744073709551615) none = .refused := by decide +kernel

-- literal record 2011
example : eval .sub (9223372036854775807) (9223372036854775808) = some (-1) ∧
    assess (-1) none = .refused := by decide +kernel

-- literal record 2014
example : eval .rem (9223372036854775807) (9223372036854775808) = some (9223372036854775807) ∧
    assess (9223372036854775807) none = .refused := by decide +kernel

-- literal record 2016
example : eval .sub (9223372036854775807) (9223372036854775809) = some (-2) ∧
    assess (-2) none = .refused := by decide +kernel

-- literal record 2019
example : eval .rem (9223372036854775807) (9223372036854775809) = some (9223372036854775807) ∧
    assess (9223372036854775807) none = .refused := by decide +kernel

-- literal record 2021
example : eval .sub (9223372036854775807) (18446744073709551615) = some (-9223372036854775808) ∧
    assess (-9223372036854775808) none = .refused := by decide +kernel

-- literal record 2024
example : eval .rem (9223372036854775807) (18446744073709551615) = some (9223372036854775807) ∧
    assess (9223372036854775807) none = .refused := by decide +kernel

-- literal record 2025
example : eval .add (9223372036854775808) (-9223372036854775808) = some (0) ∧
    assess (0) none = .refused := by decide +kernel

-- literal record 2028
example : eval .div (9223372036854775808) (-9223372036854775808) = some (-1) ∧
    assess (-1) none = .refused := by decide +kernel

-- literal record 2029
example : eval .rem (9223372036854775808) (-9223372036854775808) = some (0) ∧
    assess (0) none = .refused := by decide +kernel

-- literal record 2030
example : eval .add (9223372036854775808) (-9007199254740993) = some (9214364837600034815) ∧
    assess (9214364837600034815) none = .refused := by decide +kernel

-- literal record 2031
example : eval .sub (9223372036854775808) (-9007199254740993) = some (9232379236109516801) ∧
    assess (9232379236109516801) none = .refused := by decide +kernel

-- literal record 2034
example : eval .rem (9223372036854775808) (-9007199254740993) = some (9007199254739969) ∧
    assess (9007199254739969) none = .refused := by decide +kernel

-- literal record 2035
example : eval .add (9223372036854775808) (-9007199254740992) = some (9214364837600034816) ∧
    assess (9214364837600034816) none = .refused := by decide +kernel

-- literal record 2036
example : eval .sub (9223372036854775808) (-9007199254740992) = some (9232379236109516800) ∧
    assess (9232379236109516800) none = .refused := by decide +kernel

-- literal record 2038
example : eval .div (9223372036854775808) (-9007199254740992) = some (-1024) ∧
    assess (-1024) none = .refused := by decide +kernel

-- literal record 2039
example : eval .rem (9223372036854775808) (-9007199254740992) = some (0) ∧
    assess (0) none = .refused := by decide +kernel

-- literal record 2040
example : eval .add (9223372036854775808) (-3) = some (9223372036854775805) ∧
    assess (9223372036854775805) none = .refused := by decide +kernel

-- literal record 2041
example : eval .sub (9223372036854775808) (-3) = some (9223372036854775811) ∧
    assess (9223372036854775811) none = .refused := by decide +kernel

-- literal record 2044
example : eval .rem (9223372036854775808) (-3) = some (2) ∧
    assess (2) none = .refused := by decide +kernel

-- literal record 2045
example : eval .add (9223372036854775808) (-1) = some (9223372036854775807) ∧
    assess (9223372036854775807) none = .refused := by decide +kernel

-- literal record 2046
example : eval .sub (9223372036854775808) (-1) = some (9223372036854775809) ∧
    assess (9223372036854775809) none = .refused := by decide +kernel

-- literal record 2047
example : eval .mul (9223372036854775808) (-1) = some (-9223372036854775808) ∧
    assess (-9223372036854775808) none = .refused := by decide +kernel

-- literal record 2048
example : eval .div (9223372036854775808) (-1) = some (-9223372036854775808) ∧
    assess (-9223372036854775808) none = .refused := by decide +kernel

-- literal record 2049
example : eval .rem (9223372036854775808) (-1) = some (0) ∧
    assess (0) none = .refused := by decide +kernel

-- literal record 2050
example : eval .add (9223372036854775808) (0) = some (9223372036854775808) ∧
    assess (9223372036854775808) none = .refused := by decide +kernel

-- literal record 2051
example : eval .sub (9223372036854775808) (0) = some (9223372036854775808) ∧
    assess (9223372036854775808) none = .refused := by decide +kernel

-- literal record 2052
example : eval .mul (9223372036854775808) (0) = some (0) ∧
    assess (0) none = .refused := by decide +kernel

-- literal record 2055
example : eval .add (9223372036854775808) (1) = some (9223372036854775809) ∧
    assess (9223372036854775809) none = .refused := by decide +kernel

-- literal record 2056
example : eval .sub (9223372036854775808) (1) = some (9223372036854775807) ∧
    assess (9223372036854775807) none = .refused := by decide +kernel

-- literal record 2057
example : eval .mul (9223372036854775808) (1) = some (9223372036854775808) ∧
    assess (9223372036854775808) none = .refused := by decide +kernel

-- literal record 2058
example : eval .div (9223372036854775808) (1) = some (9223372036854775808) ∧
    assess (9223372036854775808) none = .refused := by decide +kernel

-- literal record 2059
example : eval .rem (9223372036854775808) (1) = some (0) ∧
    assess (0) none = .refused := by decide +kernel

-- literal record 2060
example : eval .add (9223372036854775808) (2) = some (9223372036854775810) ∧
    assess (9223372036854775810) none = .refused := by decide +kernel

-- literal record 2061
example : eval .sub (9223372036854775808) (2) = some (9223372036854775806) ∧
    assess (9223372036854775806) none = .refused := by decide +kernel

-- literal record 2063
example : eval .div (9223372036854775808) (2) = some (4611686018427387904) ∧
    assess (4611686018427387904) none = .refused := by decide +kernel

-- literal record 2064
example : eval .rem (9223372036854775808) (2) = some (0) ∧
    assess (0) none = .refused := by decide +kernel

-- literal record 2065
example : eval .add (9223372036854775808) (3) = some (9223372036854775811) ∧
    assess (9223372036854775811) none = .refused := by decide +kernel

-- literal record 2066
example : eval .sub (9223372036854775808) (3) = some (9223372036854775805) ∧
    assess (9223372036854775805) none = .refused := by decide +kernel

-- literal record 2069
example : eval .rem (9223372036854775808) (3) = some (2) ∧
    assess (2) none = .refused := by decide +kernel

-- literal record 2070
example : eval .add (9223372036854775808) (9007199254740992) = some (9232379236109516800) ∧
    assess (9232379236109516800) none = .refused := by decide +kernel

-- literal record 2071
example : eval .sub (9223372036854775808) (9007199254740992) = some (9214364837600034816) ∧
    assess (9214364837600034816) none = .refused := by decide +kernel

-- literal record 2073
example : eval .div (9223372036854775808) (9007199254740992) = some (1024) ∧
    assess (1024) none = .refused := by decide +kernel

-- literal record 2074
example : eval .rem (9223372036854775808) (9007199254740992) = some (0) ∧
    assess (0) none = .refused := by decide +kernel

-- literal record 2075
example : eval .add (9223372036854775808) (9007199254740993) = some (9232379236109516801) ∧
    assess (9232379236109516801) none = .refused := by decide +kernel

-- literal record 2076
example : eval .sub (9223372036854775808) (9007199254740993) = some (9214364837600034815) ∧
    assess (9214364837600034815) none = .refused := by decide +kernel

-- literal record 2079
example : eval .rem (9223372036854775808) (9007199254740993) = some (9007199254739969) ∧
    assess (9007199254739969) none = .refused := by decide +kernel

-- literal record 2080
example : eval .add (9223372036854775808) (9223372036854775807) = some (18446744073709551615) ∧
    assess (18446744073709551615) none = .refused := by decide +kernel

-- literal record 2081
example : eval .sub (9223372036854775808) (9223372036854775807) = some (1) ∧
    assess (1) none = .refused := by decide +kernel

-- literal record 2084
example : eval .rem (9223372036854775808) (9223372036854775807) = some (1) ∧
    assess (1) none = .refused := by decide +kernel

-- literal record 2086
example : eval .sub (9223372036854775808) (9223372036854775808) = some (0) ∧
    assess (0) none = .refused := by decide +kernel

-- literal record 2088
example : eval .div (9223372036854775808) (9223372036854775808) = some (1) ∧
    assess (1) none = .refused := by decide +kernel

-- literal record 2089
example : eval .rem (9223372036854775808) (9223372036854775808) = some (0) ∧
    assess (0) none = .refused := by decide +kernel

-- literal record 2091
example : eval .sub (9223372036854775808) (9223372036854775809) = some (-1) ∧
    assess (-1) none = .refused := by decide +kernel

-- literal record 2094
example : eval .rem (9223372036854775808) (9223372036854775809) = some (9223372036854775808) ∧
    assess (9223372036854775808) none = .refused := by decide +kernel

-- literal record 2096
example : eval .sub (9223372036854775808) (18446744073709551615) = some (-9223372036854775807) ∧
    assess (-9223372036854775807) none = .refused := by decide +kernel

-- literal record 2099
example : eval .rem (9223372036854775808) (18446744073709551615) = some (9223372036854775808) ∧
    assess (9223372036854775808) none = .refused := by decide +kernel

-- literal record 2100
example : eval .add (9223372036854775809) (-9223372036854775808) = some (1) ∧
    assess (1) none = .refused := by decide +kernel

-- literal record 2104
example : eval .rem (9223372036854775809) (-9223372036854775808) = some (1) ∧
    assess (1) none = .refused := by decide +kernel

-- literal record 2105
example : eval .add (9223372036854775809) (-9007199254740993) = some (9214364837600034816) ∧
    assess (9214364837600034816) none = .refused := by decide +kernel

-- literal record 2106
example : eval .sub (9223372036854775809) (-9007199254740993) = some (9232379236109516802) ∧
    assess (9232379236109516802) none = .refused := by decide +kernel

-- literal record 2109
example : eval .rem (9223372036854775809) (-9007199254740993) = some (9007199254739970) ∧
    assess (9007199254739970) none = .refused := by decide +kernel

-- literal record 2110
example : eval .add (9223372036854775809) (-9007199254740992) = some (9214364837600034817) ∧
    assess (9214364837600034817) none = .refused := by decide +kernel

-- literal record 2111
example : eval .sub (9223372036854775809) (-9007199254740992) = some (9232379236109516801) ∧
    assess (9232379236109516801) none = .refused := by decide +kernel

-- literal record 2114
example : eval .rem (9223372036854775809) (-9007199254740992) = some (1) ∧
    assess (1) none = .refused := by decide +kernel

-- literal record 2115
example : eval .add (9223372036854775809) (-3) = some (9223372036854775806) ∧
    assess (9223372036854775806) none = .refused := by decide +kernel

-- literal record 2116
example : eval .sub (9223372036854775809) (-3) = some (9223372036854775812) ∧
    assess (9223372036854775812) none = .refused := by decide +kernel

-- literal record 2118
example : eval .div (9223372036854775809) (-3) = some (-3074457345618258603) ∧
    assess (-3074457345618258603) none = .refused := by decide +kernel

-- literal record 2119
example : eval .rem (9223372036854775809) (-3) = some (0) ∧
    assess (0) none = .refused := by decide +kernel

-- literal record 2120
example : eval .add (9223372036854775809) (-1) = some (9223372036854775808) ∧
    assess (9223372036854775808) none = .refused := by decide +kernel

-- literal record 2121
example : eval .sub (9223372036854775809) (-1) = some (9223372036854775810) ∧
    assess (9223372036854775810) none = .refused := by decide +kernel

-- literal record 2124
example : eval .rem (9223372036854775809) (-1) = some (0) ∧
    assess (0) none = .refused := by decide +kernel

-- literal record 2125
example : eval .add (9223372036854775809) (0) = some (9223372036854775809) ∧
    assess (9223372036854775809) none = .refused := by decide +kernel

-- literal record 2126
example : eval .sub (9223372036854775809) (0) = some (9223372036854775809) ∧
    assess (9223372036854775809) none = .refused := by decide +kernel

-- literal record 2127
example : eval .mul (9223372036854775809) (0) = some (0) ∧
    assess (0) none = .refused := by decide +kernel

-- literal record 2130
example : eval .add (9223372036854775809) (1) = some (9223372036854775810) ∧
    assess (9223372036854775810) none = .refused := by decide +kernel

-- literal record 2131
example : eval .sub (9223372036854775809) (1) = some (9223372036854775808) ∧
    assess (9223372036854775808) none = .refused := by decide +kernel

-- literal record 2132
example : eval .mul (9223372036854775809) (1) = some (9223372036854775809) ∧
    assess (9223372036854775809) none = .refused := by decide +kernel

-- literal record 2133
example : eval .div (9223372036854775809) (1) = some (9223372036854775809) ∧
    assess (9223372036854775809) none = .refused := by decide +kernel

-- literal record 2134
example : eval .rem (9223372036854775809) (1) = some (0) ∧
    assess (0) none = .refused := by decide +kernel

-- literal record 2135
example : eval .add (9223372036854775809) (2) = some (9223372036854775811) ∧
    assess (9223372036854775811) none = .refused := by decide +kernel

-- literal record 2136
example : eval .sub (9223372036854775809) (2) = some (9223372036854775807) ∧
    assess (9223372036854775807) none = .refused := by decide +kernel

-- literal record 2139
example : eval .rem (9223372036854775809) (2) = some (1) ∧
    assess (1) none = .refused := by decide +kernel

-- literal record 2140
example : eval .add (9223372036854775809) (3) = some (9223372036854775812) ∧
    assess (9223372036854775812) none = .refused := by decide +kernel

-- literal record 2141
example : eval .sub (9223372036854775809) (3) = some (9223372036854775806) ∧
    assess (9223372036854775806) none = .refused := by decide +kernel

-- literal record 2143
example : eval .div (9223372036854775809) (3) = some (3074457345618258603) ∧
    assess (3074457345618258603) none = .refused := by decide +kernel

-- literal record 2144
example : eval .rem (9223372036854775809) (3) = some (0) ∧
    assess (0) none = .refused := by decide +kernel

-- literal record 2145
example : eval .add (9223372036854775809) (9007199254740992) = some (9232379236109516801) ∧
    assess (9232379236109516801) none = .refused := by decide +kernel

-- literal record 2146
example : eval .sub (9223372036854775809) (9007199254740992) = some (9214364837600034817) ∧
    assess (9214364837600034817) none = .refused := by decide +kernel

-- literal record 2149
example : eval .rem (9223372036854775809) (9007199254740992) = some (1) ∧
    assess (1) none = .refused := by decide +kernel

-- literal record 2150
example : eval .add (9223372036854775809) (9007199254740993) = some (9232379236109516802) ∧
    assess (9232379236109516802) none = .refused := by decide +kernel

-- literal record 2151
example : eval .sub (9223372036854775809) (9007199254740993) = some (9214364837600034816) ∧
    assess (9214364837600034816) none = .refused := by decide +kernel

-- literal record 2154
example : eval .rem (9223372036854775809) (9007199254740993) = some (9007199254739970) ∧
    assess (9007199254739970) none = .refused := by decide +kernel

-- literal record 2156
example : eval .sub (9223372036854775809) (9223372036854775807) = some (2) ∧
    assess (2) none = .refused := by decide +kernel

-- literal record 2159
example : eval .rem (9223372036854775809) (9223372036854775807) = some (2) ∧
    assess (2) none = .refused := by decide +kernel

-- literal record 2161
example : eval .sub (9223372036854775809) (9223372036854775808) = some (1) ∧
    assess (1) none = .refused := by decide +kernel

-- literal record 2164
example : eval .rem (9223372036854775809) (9223372036854775808) = some (1) ∧
    assess (1) none = .refused := by decide +kernel

-- literal record 2166
example : eval .sub (9223372036854775809) (9223372036854775809) = some (0) ∧
    assess (0) none = .refused := by decide +kernel

-- literal record 2168
example : eval .div (9223372036854775809) (9223372036854775809) = some (1) ∧
    assess (1) none = .refused := by decide +kernel

-- literal record 2169
example : eval .rem (9223372036854775809) (9223372036854775809) = some (0) ∧
    assess (0) none = .refused := by decide +kernel

-- literal record 2171
example : eval .sub (9223372036854775809) (18446744073709551615) = some (-9223372036854775806) ∧
    assess (-9223372036854775806) none = .refused := by decide +kernel

-- literal record 2174
example : eval .rem (9223372036854775809) (18446744073709551615) = some (9223372036854775809) ∧
    assess (9223372036854775809) none = .refused := by decide +kernel

-- literal record 2175
example : eval .add (18446744073709551615) (-9223372036854775808) = some (9223372036854775807) ∧
    assess (9223372036854775807) none = .refused := by decide +kernel

-- literal record 2179
example : eval .rem (18446744073709551615) (-9223372036854775808) = some (9223372036854775807) ∧
    assess (9223372036854775807) none = .refused := by decide +kernel

-- literal record 2180
example : eval .add (18446744073709551615) (-9007199254740993) = some (18437736874454810622) ∧
    assess (18437736874454810622) none = .refused := by decide +kernel

-- literal record 2184
example : eval .rem (18446744073709551615) (-9007199254740993) = some (9007199254738944) ∧
    assess (9007199254738944) none = .refused := by decide +kernel

-- literal record 2185
example : eval .add (18446744073709551615) (-9007199254740992) = some (18437736874454810623) ∧
    assess (18437736874454810623) none = .refused := by decide +kernel

-- literal record 2189
example : eval .rem (18446744073709551615) (-9007199254740992) = some (9007199254740991) ∧
    assess (9007199254740991) none = .refused := by decide +kernel

-- literal record 2190
example : eval .add (18446744073709551615) (-3) = some (18446744073709551612) ∧
    assess (18446744073709551612) none = .refused := by decide +kernel

-- literal record 2193
example : eval .div (18446744073709551615) (-3) = some (-6148914691236517205) ∧
    assess (-6148914691236517205) none = .refused := by decide +kernel

-- literal record 2194
example : eval .rem (18446744073709551615) (-3) = some (0) ∧
    assess (0) none = .refused := by decide +kernel

-- literal record 2195
example : eval .add (18446744073709551615) (-1) = some (18446744073709551614) ∧
    assess (18446744073709551614) none = .refused := by decide +kernel

-- literal record 2199
example : eval .rem (18446744073709551615) (-1) = some (0) ∧
    assess (0) none = .refused := by decide +kernel

-- literal record 2200
example : eval .add (18446744073709551615) (0) = some (18446744073709551615) ∧
    assess (18446744073709551615) none = .refused := by decide +kernel

-- literal record 2201
example : eval .sub (18446744073709551615) (0) = some (18446744073709551615) ∧
    assess (18446744073709551615) none = .refused := by decide +kernel

-- literal record 2202
example : eval .mul (18446744073709551615) (0) = some (0) ∧
    assess (0) none = .refused := by decide +kernel

-- literal record 2206
example : eval .sub (18446744073709551615) (1) = some (18446744073709551614) ∧
    assess (18446744073709551614) none = .refused := by decide +kernel

-- literal record 2207
example : eval .mul (18446744073709551615) (1) = some (18446744073709551615) ∧
    assess (18446744073709551615) none = .refused := by decide +kernel

-- literal record 2208
example : eval .div (18446744073709551615) (1) = some (18446744073709551615) ∧
    assess (18446744073709551615) none = .refused := by decide +kernel

-- literal record 2209
example : eval .rem (18446744073709551615) (1) = some (0) ∧
    assess (0) none = .refused := by decide +kernel

-- literal record 2211
example : eval .sub (18446744073709551615) (2) = some (18446744073709551613) ∧
    assess (18446744073709551613) none = .refused := by decide +kernel

-- literal record 2214
example : eval .rem (18446744073709551615) (2) = some (1) ∧
    assess (1) none = .refused := by decide +kernel

-- literal record 2216
example : eval .sub (18446744073709551615) (3) = some (18446744073709551612) ∧
    assess (18446744073709551612) none = .refused := by decide +kernel

-- literal record 2218
example : eval .div (18446744073709551615) (3) = some (6148914691236517205) ∧
    assess (6148914691236517205) none = .refused := by decide +kernel

-- literal record 2219
example : eval .rem (18446744073709551615) (3) = some (0) ∧
    assess (0) none = .refused := by decide +kernel

-- literal record 2221
example : eval .sub (18446744073709551615) (9007199254740992) = some (18437736874454810623) ∧
    assess (18437736874454810623) none = .refused := by decide +kernel

-- literal record 2224
example : eval .rem (18446744073709551615) (9007199254740992) = some (9007199254740991) ∧
    assess (9007199254740991) none = .refused := by decide +kernel

-- literal record 2226
example : eval .sub (18446744073709551615) (9007199254740993) = some (18437736874454810622) ∧
    assess (18437736874454810622) none = .refused := by decide +kernel

-- literal record 2229
example : eval .rem (18446744073709551615) (9007199254740993) = some (9007199254738944) ∧
    assess (9007199254738944) none = .refused := by decide +kernel

-- literal record 2231
example : eval .sub (18446744073709551615) (9223372036854775807) = some (9223372036854775808) ∧
    assess (9223372036854775808) none = .refused := by decide +kernel

-- literal record 2234
example : eval .rem (18446744073709551615) (9223372036854775807) = some (1) ∧
    assess (1) none = .refused := by decide +kernel

-- literal record 2236
example : eval .sub (18446744073709551615) (9223372036854775808) = some (9223372036854775807) ∧
    assess (9223372036854775807) none = .refused := by decide +kernel

-- literal record 2239
example : eval .rem (18446744073709551615) (9223372036854775808) = some (9223372036854775807) ∧
    assess (9223372036854775807) none = .refused := by decide +kernel

-- literal record 2241
example : eval .sub (18446744073709551615) (9223372036854775809) = some (9223372036854775806) ∧
    assess (9223372036854775806) none = .refused := by decide +kernel

-- literal record 2244
example : eval .rem (18446744073709551615) (9223372036854775809) = some (9223372036854775806) ∧
    assess (9223372036854775806) none = .refused := by decide +kernel

-- literal record 2246
example : eval .sub (18446744073709551615) (18446744073709551615) = some (0) ∧
    assess (0) none = .refused := by decide +kernel

-- literal record 2248
example : eval .div (18446744073709551615) (18446744073709551615) = some (1) ∧
    assess (1) none = .refused := by decide +kernel

-- literal record 2249
example : eval .rem (18446744073709551615) (18446744073709551615) = some (0) ∧
    assess (0) none = .refused := by decide +kernel
end RecoveredNumbers
