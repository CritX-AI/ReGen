import Deploy
/- Literal review paths for the enclosed ASCII fixture. quote assumes the
   external atom grammar. Use portable.py for validated inputs, never this
   serializer on arbitrary strings. There is no general verified text parser. -/
namespace DeployWire
open Deploy

def quote (s : String) := "\"" ++ s ++ "\""
def args (w : Launch) := "[" ++ String.intercalate "," (w.argv.map quote) ++ "]"
def podEnv (p : String × String) :=
  "{\"name\":" ++ quote p.1 ++ ",\"value\":" ++ quote p.2 ++ "}"
def nixEnv (p : String × String) := quote p.1 ++ ":" ++ quote p.2
def unitEnv (p : String × String) := "Environment=" ++ p.1 ++ "=" ++ p.2 ++ "\n"

def render (t : Platform) (w : Launch) : String :=
  match t with
  | .pod => "{\"apiVersion\":\"v1\",\"kind\":\"Pod\",\"metadata\":{\"name\":" ++ quote w.logical ++
      "},\"spec\":{\"containers\":[{\"args\":" ++ args w ++ ",\"env\":[" ++
      String.intercalate "," (w.env.map podEnv) ++ "],\"image\":" ++ quote w.image ++
      ",\"name\":\"main\"}],\"restartPolicy\":\"Never\"}}\n"
  | .nixos => "{\"backend\":\"podman\",\"containers\":{" ++ quote w.logical ++
      ":{\"autoStart\":false,\"cmd\":" ++ args w ++ ",\"entrypoint\":null,\"environment\":{" ++
      String.intercalate "," (w.env.map nixEnv) ++ "},\"image\":" ++ quote w.image ++ "}}}\n"
  | .quadlet => "[Container]\nImage=" ++ w.image ++ "\nLabel=io.critx.workload=" ++ w.logical ++
      "\nExec=" ++ String.intercalate " " w.argv ++ "\n" ++ String.join (w.env.map unitEnv)

def artifact (s : Config) := (project s).map (render (platform s))

theorem image_iff {a t s u} (ok : convert a t s = some u) (str : String) :
    artifact u = some str ↔ ∃ w, project s = some w ∧ render t w = str := by
  obtain ⟨eq,h,_⟩ := same_launch ok
  rw [artifact,eq,← h,Option.map_eq_some_iff]

theorem back_bytes {a t s u} (ok : convert a t s = some u) :
    (convert a (platform s) u).bind artifact = artifact s := by
  rw [round_trip ok]; rfl

theorem path {a s u ts} (ok : travel a ts s = some u) (t : Platform) :
    (convert a t u).bind artifact = (convert a t s).bind artifact := by rw [chain ok]

def reviewer : Launch := ⟨"reviewer","registry.example.invalid/critx/reviewer@sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
    ["inspect", "--mode=offline", "--limit=2"],
    [("PUBLIC_LEVEL","info"),("PUBLIC_REGION","eu-test")]⟩

def file : Platform → String
  | .pod => "{\"apiVersion\":\"v1\",\"kind\":\"Pod\",\"metadata\":{\"name\":\"reviewer\"},\"spec\":{\"containers\":[{\"args\":[\"inspect\",\"--mode=offline\",\"--limit=2\"],\"env\":[{\"name\":\"PUBLIC_LEVEL\",\"value\":\"info\"},{\"name\":\"PUBLIC_REGION\",\"value\":\"eu-test\"}],\"image\":\"registry.example.invalid/critx/reviewer@sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef\",\"name\":\"main\"}],\"restartPolicy\":\"Never\"}}\n"
  | .nixos => "{\"backend\":\"podman\",\"containers\":{\"reviewer\":{\"autoStart\":false,\"cmd\":[\"inspect\",\"--mode=offline\",\"--limit=2\"],\"entrypoint\":null,\"environment\":{\"PUBLIC_LEVEL\":\"info\",\"PUBLIC_REGION\":\"eu-test\"},\"image\":\"registry.example.invalid/critx/reviewer@sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef\"}}}\n"
  | .quadlet => "[Container]\nImage=registry.example.invalid/critx/reviewer@sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef\nLabel=io.critx.workload=reviewer\nExec=inspect --mode=offline --limit=2\nEnvironment=PUBLIC_LEVEL=info\nEnvironment=PUBLIC_REGION=eu-test\n"

theorem shape_ok : shape reviewer = true := by decide +kernel
theorem all_targets (i t : Platform) :
    convert only t (emit i reviewer) = some (emit t reviewer) :=
  progress permitted (inverse shape_ok _) _

theorem emitted (t : Platform) : artifact (emit t reviewer) = some (file t) := by
  rw [artifact,inverse shape_ok,platform_emit]
  cases t <;> decide +kernel

theorem six_routes (i t : Platform) :
    (convert only t (emit i reviewer)).bind artifact = some (file t) := by
  rw [all_targets]; exact emitted _

theorem nonportable (p t : Platform) :
    convert {only with needs := [.image,.readiness]} t (emit p reviewer) = none :=
  no_implicit (d:=.readiness) (by simp) rfl _ _
theorem neither_full_nor_local (p t : Platform) :
    convert {only with needs := [.host]} t (emit p reviewer) = none ∧
    convert {only with needs := [.rollout]} t (emit p reviewer) = none :=
  ⟨no_implicit (d:=.host) (by simp) rfl _ _, no_implicit (d:=.rollout) (by simp) rfl _ _⟩
theorem provenance_essential : ¬ Contracts.Determines project platform :=
  label_insufficient _ shape_ok

example : (convert only .nixos (emit .pod reviewer)).bind artifact = some (file .nixos) := by decide +kernel
example : (convert only .quadlet (emit .pod reviewer)).bind artifact = some (file .quadlet) := by decide +kernel
example : (convert only .pod (emit .nixos reviewer)).bind artifact = some (file .pod) := by decide +kernel
example : (convert only .quadlet (emit .nixos reviewer)).bind artifact = some (file .quadlet) := by decide +kernel
example : (convert only .pod (emit .quadlet reviewer)).bind artifact = some (file .pod) := by decide +kernel
example : (convert only .nixos (emit .quadlet reviewer)).bind artifact = some (file .nixos) := by decide +kernel
end DeployWire
