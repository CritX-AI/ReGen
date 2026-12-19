#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Prepare and run the pinned reference engines of the requirements formats.

Usage: python3 scripts/reference_engines.py list
       python3 scripts/reference_engines.py prepare [--engine NAME]... [--output DIRECTORY] [--offline]
       python3 scripts/reference_engines.py run ENGINE INPUT --result FILE [--needs-config TOML | --needs-project CONFIG_OUT] [--show NAME]...

A reference engine is another implementation of a format: Docutils, Sphinx with Sphinx-Needs, the strictdoc
`reqif` parser, xmllint with the normative ReqIF schema, the SysML v2 Pilot Implementation. The repository keeps
pins only (crates/regen-formats/tests/engines/engines.json): every artifact with its URL, size and SHA-256.

`prepare` is the only command that uses the network. It downloads each pinned artifact from its recorded HTTPS
URL with a fixed user agent and nothing else, verifies size and SHA-256 before use, and builds one isolated
environment per engine in a new directory: a virtual environment into which exactly the pinned wheels are
installed with hash checking and no index, the schema files behind a local XML catalog, or the kernel archive's
selected members. Nothing is installed into the system or the user's Python. An environment that exists is
re-verified against the pins without the network. The output directory (default .regen-engines at the
repository root, or REGEN_ENGINES_DIR) is ignored by git and by every source inventory.

`run` executes one prepared engine on the given input without the network and writes its output as a reference
artifact, with a record beside it (FILE.engine.json) that names the engine, its version, the origin to state
in `regen measure --reference-origin`, and the digests of input, resources and output. What an engine says is
an observation about that input by that engine; independence from ReGen's own reader is stated per engine in
docs/agents/qualification.md, never assumed.
"""
import argparse
import hashlib
import http.client
import json
import os
from pathlib import Path, PurePosixPath
import re
import runpy
import shutil
import subprocess
import sys
import tempfile
import urllib.request
from urllib.parse import urlsplit
import zipfile

ROOT = Path(__file__).resolve().parents[1]
PINS = "crates/regen-formats/tests/engines/engines.json"
PIN_FORMAT = "regen.reference-engines/1"
RECEIPT_FORMAT = "regen.reference-engine-environment/1"
ARTIFACT_FORMAT = "regen.reference-artifact/1"
OUTPUT = ".regen-engines"
USER_AGENT = "regen-reference-engines"
# A release asset is served through one redirect to the asset store; no other redirect is followed.
HOSTS = frozenset({"files.pythonhosted.org", "www.omg.org", "www.w3.org", "github.com"})
REDIRECTS = {"github.com": "release-assets.githubusercontent.com"}
MAX_ARTIFACT = 192 * 1024 * 1024
MAX_OUTPUT = 64 * 1024 * 1024
NAME = re.compile(r"[a-z0-9][a-z0-9._-]{0,63}")
FILE = re.compile(r"[A-Za-z0-9][A-Za-z0-9._+-]{0,199}")
SHA256 = re.compile(r"[0-9a-f]{64}")
KINDS = {"python", "host-tool", "java"}
CONF = ('project = "reference"\nextensions = ["sphinx_needs"]\nneeds_from_toml = {configuration!r}\nroot_doc = {document!r}\n'
        'exclude_patterns = []\nneeds_build_json = True\n')


# Only a specimen rejection crosses the runner boundary as EX_DATAERR.
SPECIMEN_REJECTED = 65
REQIF_READER = """
import runpy, sys
script = sys.argv.pop(1)
reader = runpy.run_path(script)
try:
    reader["main"]()
except KeyError as error:
    # A fragment can reference a type absent from the parser's object model.
    frame = error.__traceback__.tb_next
    if frame.tb_next or frame.tb_frame.f_code is not reader["main"].__code__:
        raise
    print("unresolved ReqIF reference:", error, file=sys.stderr)
    sys.exit(65)
"""


class Refusal(Exception):
    """A pin, artifact, environment or run differs from what the repository records."""


def require(condition, message):
    if not condition:
        raise Refusal(message)


def sha256(data):
    return hashlib.sha256(data).hexdigest()


def file_sha256(path):
    with open(path, "rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def pinned_url(url, context):
    parts = urlsplit(url) if isinstance(url, str) else None
    require(parts is not None and parts.scheme == "https" and parts.hostname in HOSTS and parts.port is None and parts.username is None
            and parts.password is None and not parts.query and not parts.fragment, f"{context}: not a plain HTTPS URL on a pinned host: {url!r}")


def load_pins(root=ROOT):
    """Read and validate the engine pins; return engines by name. Uses no network."""
    pins = json.loads((root / PINS).read_text(encoding="utf-8"))
    require(pins.get("format") == PIN_FORMAT and pins.get("preparer") == "scripts/reference_engines.py", f"{PINS}: not a {PIN_FORMAT} file")
    pythons = pins.get("pythons")
    require(isinstance(pythons, list) and pythons and all(isinstance(minor, str) and re.fullmatch(r"3\.\d{1,2}", minor) for minor in pythons), f"{PINS}: interpreter minors")
    engines = {}
    for engine in pins.get("engines") or []:
        name = engine.get("engine")
        require(isinstance(name, str) and NAME.fullmatch(name) is not None and name not in engines, f"{PINS}: engine name")
        for key in ("version", "gives"):
            require(isinstance(engine.get(key), str) and engine[key], f"{name}: {key} is not recorded")
        require(engine.get("origin") == f"engine:{name} {engine['version'].split()[-1]}" and engine.get("kind") in KINDS, f"{name}: origin or kind")
        seen = set()
        require(isinstance(engine.get("artifacts"), list) and engine["artifacts"], f"{name}: no artifact is pinned")
        for artifact in engine["artifacts"]:
            file = artifact.get("file")
            # A wheel or an archive by its name; a schema file by host and path, a relative path of plain segments.
            require(isinstance(file, str) and file not in seen and all(FILE.fullmatch(part) is not None and part not in {".", ".."} for part in file.split("/"))
                    and (engine["kind"] == "host-tool" or "/" not in file), f"{name}: artifact file name {file!r}")
            seen.add(file)
            pinned_url(artifact.get("url"), f"{name}: {file}")
            require(isinstance(artifact.get("bytes"), int) and 0 < artifact["bytes"] <= MAX_ARTIFACT and isinstance(artifact.get("sha256"), str)
                    and SHA256.fullmatch(artifact["sha256"]) is not None, f"{name}: {file}: size and SHA-256")
            if engine["kind"] == "python":
                python = artifact.get("python")
                require(python == "any" or python in pythons, f"{name}: {file}: interpreter")
                require(file.endswith(".whl") and all(isinstance(artifact.get(key), str) and artifact[key] for key in ("package", "version", "license")), f"{name}: {file}: package, version and licence")
        if engine["kind"] != "python":
            require(isinstance(engine.get("license"), str) and engine["license"], f"{name}: licence is not recorded")
        engines[name] = {**engine, "pins_sha256": sha256(json.dumps(engine, sort_keys=True).encode()), "pythons": pythons}
    require(engines, f"{PINS}: no engine is pinned")
    return engines


class OneRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, request, stream, code, message, headers, new_url):
        origin, target = urlsplit(request.full_url), urlsplit(new_url)
        if target.scheme == "https" and REDIRECTS.get(origin.hostname) == target.hostname and target.port is None and target.username is None:
            return urllib.request.Request(new_url, headers={"User-Agent": USER_AGENT, "Accept": "*/*"})
        raise Refusal(f"{request.full_url}: redirected to an unpinned place; only the pinned URL is fetched")


def fetch(url, destination, expected_bytes):
    """Download one pinned URL into a new file; bounded by the pinned size. No credentials, no cookies."""
    pinned_url(url, "download")
    proxies = urllib.request.getproxies()
    require(all(urlsplit(value if "://" in value else "//" + value).username is None for value in proxies.values()), "the configured proxy carries credentials; this command sends none")
    opener = urllib.request.build_opener(urllib.request.ProxyHandler(proxies), OneRedirect())
    received = 0
    try:
        with opener.open(urllib.request.Request(url, headers={"User-Agent": USER_AGENT, "Accept": "*/*"}), timeout=180) as response, destination.open("xb") as output:
            while chunk := response.read(min(1 << 20, expected_bytes - received + 1)):
                received += len(chunk)
                require(received <= expected_bytes, f"{url}: larger than the pinned {expected_bytes} bytes")
                output.write(chunk)
    except (OSError, http.client.HTTPException) as error:
        raise Refusal(f"{url}: pin unavailable: {type(error).__name__}: {error}") from error


def clean_environment(home):
    """What an engine process sees: no proxy, no user configuration, no site of the invoking Python."""
    return {"PATH": os.defpath, "HOME": str(home), "LANG": "C.UTF-8", "LC_ALL": "C.UTF-8", "PYTHONNOUSERSITE": "1", "PYTHONDONTWRITEBYTECODE": "1", "PIP_CONFIG_FILE": os.devnull,
            "PIP_DISABLE_PIP_VERSION_CHECK": "1", "PIP_NO_INPUT": "1", "DOCUTILSCONFIG": os.devnull, "SOURCE_DATE_EPOCH": "0", "XML_CATALOG_FILES": "", "NO_COLOR": "1"}


def python_minor():
    return f"{sys.version_info.major}.{sys.version_info.minor}"


def selected_artifacts(engine):
    if engine["kind"] != "python":
        return engine["artifacts"]
    minor = python_minor()
    require(minor in engine["pythons"] and sys.platform == "linux" and os.uname().machine == "x86_64",
            f"{engine['engine']}: wheels are pinned for CPython {', '.join(engine['pythons'])} on Linux x86_64; this interpreter is {minor} on {sys.platform} {os.uname().machine}")
    return [artifact for artifact in engine["artifacts"] if artifact["python"] in ("any", minor)]


def java_command():
    command = os.environ.get("REGEN_ENGINE_JAVA") or shutil.which("java")
    require(command is not None, "sysml-v2-pilot: no java on PATH and REGEN_ENGINE_JAVA is not set; the engine needs a Java 21 runtime and none is installed for it")
    found = subprocess.run([command, "-version"], capture_output=True, text=True, timeout=60)
    version = re.search(r'version "(\d+)', found.stderr + found.stdout)
    require(found.returncode == 0 and version is not None and int(version.group(1)) >= 21, f"sysml-v2-pilot: {command} is not a Java 21 or later runtime")
    return command, (found.stderr + found.stdout).splitlines()[0].strip()


def host_tool(name):
    command = shutil.which(name)
    require(command is not None, f"{name} is a host tool (libxml2) and is not installed; this command installs no system package")
    found = subprocess.run([command, "--version"], capture_output=True, text=True, timeout=60)
    return command, (found.stderr + found.stdout).splitlines()[0].strip()


def extract_members(archive, members, destination):
    """The selected members of one verified zip archive, as regular files inside a new directory; nothing else."""
    count = 0
    with zipfile.ZipFile(archive) as source:
        for info in source.infolist():
            path = PurePosixPath(info.filename)
            require(not path.is_absolute() and ".." not in path.parts and "\\" not in info.filename, f"unsafe archive member: {info.filename!r}")
            if info.is_dir() or not any(info.filename == member or (member.endswith("/") and info.filename.startswith(member)) for member in members):
                continue
            require((info.external_attr >> 16) & 0o170000 in (0, 0o100000) and info.file_size <= MAX_ARTIFACT, f"archive member is not a bounded regular file: {info.filename}")
            target = destination.joinpath(*path.parts)
            target.parent.mkdir(parents=True, exist_ok=True)
            with source.open(info) as stream, target.open("xb") as output:
                shutil.copyfileobj(stream, output)
            count += 1
    require(count > 0, "archive lacks the selected members")
    return count


def encoded_mirror(library):
    """The Pilot Implementation opens its library files by percent-encoded path. Its directories have spaces, so
    each gets a sibling under its encoded name holding the same files; the archive's own files are untouched."""
    for current, _, files in os.walk(library):
        encoded = current.replace(" ", "%20")
        if encoded != current:
            os.makedirs(encoded, exist_ok=True)
            for name in files:
                target = os.path.join(encoded, name.replace(" ", "%20"))
                if not os.path.exists(target):
                    shutil.copyfile(os.path.join(current, name), target)


def verify_environment(engine, directory):
    receipt = json.loads((directory / "ENGINE.json").read_text(encoding="utf-8"))
    require(receipt.get("format") == RECEIPT_FORMAT and receipt.get("engine") == engine["engine"] and receipt.get("pins_sha256") == engine["pins_sha256"],
            f"{engine['engine']}: {directory} was prepared from other pins; remove it and prepare again")
    if engine["kind"] == "python":
        require(receipt.get("python") == python_minor(), f"{engine['engine']}: prepared for CPython {receipt.get('python')}; this interpreter is {python_minor()}")
    for artifact in receipt["artifacts"]:
        path = directory / "artifacts" / artifact["file"]
        require(path.is_file() and not path.is_symlink() and path.stat().st_size == artifact["bytes"] and file_sha256(path) == artifact["sha256"],
                f"{engine['engine']}: {artifact['file']} differs from its pin")
    return receipt


def prepare_engine(engine, output, download=fetch):
    """Build one engine's environment from its pins in a new directory; move it into place only when complete."""
    name = engine["engine"]
    output.mkdir(parents=True, exist_ok=True)
    staging = Path(tempfile.mkdtemp(prefix=f".partial-{name}-", dir=output))
    try:
        artifacts, store = selected_artifacts(engine), staging / "artifacts"
        store.mkdir()
        for artifact in artifacts:
            target = store / artifact["file"]
            target.parent.mkdir(parents=True, exist_ok=True)
            download(artifact["url"], target, artifact["bytes"])
            # Verified before anything opens it.
            require(target.stat().st_size == artifact["bytes"] and file_sha256(target) == artifact["sha256"], f"{name}: {artifact['file']} differs from its pinned size or SHA-256")
        receipt = {"format": RECEIPT_FORMAT, "engine": name, "version": engine["version"], "origin": engine["origin"], "pins_sha256": engine["pins_sha256"],
                   "artifacts": [{key: artifact[key] for key in ("file", "bytes", "sha256")} for artifact in artifacts]}
        environment = clean_environment(staging)
        if engine["kind"] == "python":
            subprocess.run([sys.executable, "-I", "-m", "venv", str(staging / "venv")], check=True, env=environment, timeout=600, capture_output=True)
            python = staging / "venv" / "bin" / "python"
            lines = "".join(f"./artifacts/{artifact['file']} --hash=sha256:{artifact['sha256']}\n" for artifact in artifacts)
            (staging / "requirements.txt").write_text(lines, encoding="utf-8")
            install = [str(python), "-I", "-m", "pip", "install", "--isolated", "--no-index", "--no-deps", "--require-hashes", "--no-cache-dir", "--no-compile", "-r", "requirements.txt"]
            for command in (install, [str(python), "-I", "-m", "pip", "check", "--isolated"]):
                done = subprocess.run(command, cwd=staging, env=environment, timeout=900, capture_output=True, text=True)
                require(done.returncode == 0, f"{name}: {' '.join(command[3:6])} failed: {(done.stdout + done.stderr).strip()[-600:]}")
            receipt["python"] = python_minor()
        elif engine["kind"] == "host-tool":
            receipt["tool"] = host_tool(engine["tool"])[1]
            entries = "".join(f'  <system systemId="{artifact["system_id"]}" uri="artifacts/{artifact["file"]}"/>\n  <uri name="{artifact["system_id"]}" uri="artifacts/{artifact["file"]}"/>\n'
                              for artifact in artifacts)
            (staging / "catalog.xml").write_text('<?xml version="1.0"?>\n<catalog xmlns="urn:oasis:names:tc:entity:xmlns:xml:catalog">\n' + entries + "</catalog>\n", encoding="utf-8")
        else:
            receipt["java"] = java_command()[1]
            for artifact in artifacts:
                extract_members(store / artifact["file"], artifact["members"], staging / "kernel")
            encoded_mirror(staging / "kernel" / "sysml" / "sysml.library")
        (staging / "ENGINE.json").write_text(json.dumps(receipt, indent=1) + "\n", encoding="utf-8")
        os.rename(staging, output / name)
        return len(artifacts), sum(artifact["bytes"] for artifact in artifacts)
    except (subprocess.SubprocessError, zipfile.BadZipFile) as error:
        raise Refusal(f"{name}: {type(error).__name__}: {error}") from error
    finally:
        shutil.rmtree(staging, ignore_errors=True)


def scrub(text, *places):
    for place in sorted({str(place) for place in places if place}, key=len, reverse=True):
        text = text.replace(place, "<local>")
    return text


def stage_project(source, project, resources):
    """Stage only pinned data members of one doc_test project. Never copy a Python file."""
    tests = ROOT / "crates/regen-formats/tests"
    importer = runpy.run_path(str(tests / "import_upstream_requirements.py"))
    root = Path(os.environ.get("REGEN_UPSTREAM_DIR") or ROOT / ".regen-upstream").resolve()
    prefix = "sphinx-needs/" + importer["DOC_TEST"]
    require(source.is_relative_to(root / prefix), "not a materialized doc_test source")
    name = source.relative_to(root / prefix).parts[0]
    prefix += name + "/"
    manifest = json.loads(resources["project-manifest"].read_bytes())
    files = {}
    for entry in manifest["files"]:
        if entry["path"].startswith(prefix):
            path = root / entry["path"]
            require(path.stat().st_size == entry["bytes"] <= MAX_OUTPUT, "project member size differs")
            data = path.read_bytes()
            require(sha256(data) == entry["sha256"], "project member digest differs")
            relative = entry["path"].removeprefix(prefix)
            files[relative] = data
            if relative.endswith((".rst", ".json", ".toml")):
                target = project / relative
                target.parent.mkdir(parents=True, exist_ok=True)
                target.write_bytes(data)
    require(source.relative_to(root / prefix).as_posix() in files and source.suffix == ".rst", "not a pinned project source")
    configuration = importer["project_configuration"](files)
    require(configuration is not None, "no static project configuration")
    filename, data, root_doc = configuration
    expected = json.loads((tests / "sphinx_projects.json").read_bytes())
    require(sha256(data) == expected[name], "static project configuration differs from its pin")
    (project / filename).write_bytes(data)
    with resources["needs-configuration"].open("xb") as stream:
        stream.write(data)
    return filename, root_doc


# The pinned projects include live HTTP imports. Block them before DNS lookup.
SPHINX_BUILD = """
import sys
def offline(event, args):
    if event in {"socket.connect", "socket.getaddrinfo"}:
        print("offline reference build refused network access", file=sys.stderr)
        sys.exit(65)
sys.addaudithook(offline)
from sphinx.cmd.build import main
from sphinx_needs.directives.needuml import NeedumlException
try:
    sys.exit(main(sys.argv[1:]))
except NeedumlException as error:
    print(error, file=sys.stderr)
    sys.exit(65)
"""


def run_engine(engine, directory, source, resources, shown, work, export_elements=False, export_root=None):
    """Run one prepared engine; return (output bytes, exit code, messages). No network is offered to it."""
    name, environment = engine["engine"], clean_environment(work)
    python = directory / "venv" / "bin" / "python"
    if name == "docutils":
        shutil.copyfile(source, work / "input.rst")
        command = [str(python), "-I", "-m", "docutils", "--writer=xml", "--no-file-insertion", "--no-raw", "--halt=5", "--report=2", "--no-generator", "--no-datestamp", "--no-source-link", "input.rst"]
        done = subprocess.run(command, cwd=work, env=environment, capture_output=True, timeout=600)
        return done.stdout, done.returncode, done.stderr.decode("utf-8", "replace")
    if name == "sphinx-needs":
        require("needs-configuration" in resources, "sphinx-needs: --needs-config names the TOML that both this engine and the rst-needs profile read")
        project = work / "project"
        project.mkdir()
        if "project-manifest" in resources:
            filename, root_doc = stage_project(source, project, resources)
        else:
            shutil.copyfile(source, project / "index.rst")
            shutil.copyfile(resources["needs-configuration"], project / "ubproject.toml")
            filename, root_doc = "ubproject.toml", "index"
        (project / "conf.py").write_text(CONF.format(configuration=filename, document=root_doc), encoding="utf-8")
        command = [str(python), "-I", "-c", SPHINX_BUILD, "-b", "needs", "-q", "-E", "-N", "-d", str(work / "doctrees"), str(project), str(work / "built")]
        done = subprocess.run(command, cwd=work, env=environment, capture_output=True, timeout=900)
        built = work / "built" / "needs.json"
        return (built.read_bytes() if built.is_file() else b""), done.returncode, (done.stdout + done.stderr).decode("utf-8", "replace")
    if name == "reqif":
        done = subprocess.run([str(python), "-I", "-c", REQIF_READER, str(ROOT / "crates/regen-formats/tests/engines/reqif_view.py"), str(source)], cwd=work, env=environment, capture_output=True, timeout=600)
        return done.stdout, done.returncode, done.stderr.decode("utf-8", "replace")
    if name == "xmllint-reqif":
        environment["XML_CATALOG_FILES"] = str(directory / "catalog.xml")
        schema = next(artifact["file"] for artifact in engine["artifacts"] if artifact["system_id"].endswith("/reqif.xsd"))
        done = subprocess.run([host_tool("xmllint")[0], "--noout", "--nonet", "--schema", str(directory / "artifacts" / schema), str(source)], cwd=work, env=environment, capture_output=True, timeout=600)
        messages = [line for line in scrub(done.stderr.decode("utf-8", "replace"), source, directory).splitlines() if line.strip()]
        # xmllint: 0 valid; 3 or 4 the document does not validate; anything else is a failure of the run, not a verdict.
        verdict = {0: True, 3: False, 4: False}.get(done.returncode)
        return (json.dumps({"schema": "http://www.omg.org/spec/ReqIF/20110401/reqif.xsd", "valid": verdict, "messages": messages[:200]}, indent=1) + "\n").encode(), 0 if verdict is not None else done.returncode, "\n".join(messages)
    if name == "sysml-v2-pilot":
        kernel = directory / "kernel" / "sysml"
        jar = next(path for path in kernel.iterdir() if path.name.endswith("-all.jar"))
        if export_elements or export_root:
            command = [java_command()[0], "-Xmx3g", f"-Duser.home={work}", "-cp", str(jar),
                       str(ROOT / "crates/regen-formats/tests/engines/PilotElements.java"), str(kernel / "sysml.library"), str(source)]
            if export_root:
                command.append(export_root)
            done = subprocess.run(command, cwd=work, env=environment, capture_output=True, timeout=1800)
            result = work / "export.json"
            messages = done.stderr.decode("utf-8", "replace")
            if done.returncode or not result.exists():
                return b"", done.returncode or 1, messages
            require(result.stat().st_size <= MAX_OUTPUT, "sysml-v2-pilot: export exceeds the bound")
            if export_root:
                return result.read_bytes(), 0, messages
            elements = []
            for row in json.loads(result.read_bytes()):
                payload = row["payload"]
                require(row["identity"] == {"@id": payload["@id"]}, "Pilot export: identity differs from payload")
                elements.append(json.dumps(payload, ensure_ascii=False, separators=(",", ":")))
            return ("[\n" + ",\n".join(elements) + "\n]\n").encode(), 0, messages
        text = source.read_text(encoding="utf-8")
        require(not any(line.strip() in {"%", "%%"} for line in text.splitlines()), "sysml-v2-pilot: the model holds a line that is the engine's own input delimiter")
        script = "%\n" + text + ("" if text.endswith("\n") else "\n") + "%\n" + "".join(f"%show {item}\n" for item in shown) + "%exit\n"
        done = subprocess.run([java_command()[0], "-Xmx3g", "-cp", str(jar), "org.omg.sysml.interactive.SysMLInteractive", str(kernel / "sysml.library")],
                              cwd=work, env=environment, input=script.encode(), capture_output=True, timeout=1800)
        answers = re.split(r"(?m)^\d+> ", "\n".join(line for line in done.stdout.decode("utf-8", "replace").splitlines() if not line.startswith("Reading ")))[1:]
        parsed = [line for line in (answers[0] if answers else "").splitlines() if line.strip()]
        errors = [line for line in parsed if line.startswith("ERROR")]
        # Element identifiers are minted per run; the reference states kind, short name and name.
        elements = [re.sub(r" \([0-9a-f-]{36}\)$", "", line) for line in parsed if not line.startswith(("ERROR", "WARNING"))]
        result = {"accepted": bool(answers) and not errors, "elements": elements, "errors": errors, "warnings": [line for line in parsed if line.startswith("WARNING")],
                  "shown": {item: re.sub(r"\([0-9a-f-]{36}\)", "(id)", answer).rstrip("\n") for item, answer in zip(shown, answers[1:])}}
        return (json.dumps(result, indent=1, ensure_ascii=False) + "\n").encode(), done.returncode if answers else (done.returncode or 1), scrub(done.stderr.decode("utf-8", "replace"), directory, work)
    raise Refusal(f"{name}: no runner")


def default_output(root=ROOT):
    return Path(os.environ.get("REGEN_ENGINES_DIR") or root / OUTPUT)


def main(arguments=None, download=fetch):
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("--root", type=Path, default=ROOT, help=argparse.SUPPRESS)
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("list", help="print each engine's pin and exit; reads pins only")
    prepare = commands.add_parser("prepare", help="build or re-verify the engine environments from the pins")
    prepare.add_argument("--engine", action="append", metavar="NAME", help="engine to prepare; default: every pinned engine")
    prepare.add_argument("--offline", action="store_true", help="never use the network: verify what exists and fail for an engine that is not prepared")
    run = commands.add_parser("run", help="run one prepared engine on an input and write a reference artifact")
    run.add_argument("engine")
    run.add_argument("input", type=Path)
    run.add_argument("--needs-config", type=Path, help="the Sphinx-Needs configuration (TOML with a [needs] table)")
    run.add_argument("--needs-project", type=Path, metavar="CONFIG_OUT",
                     help="build the pinned doc_test project containing INPUT and write the shared static TOML to CONFIG_OUT")
    run.add_argument("--show", action="append", default=[], metavar="NAME", help="sysml-v2-pilot: also list this element as the engine resolved it")
    run.add_argument("--result", type=Path, required=True, dest="result", metavar="FILE", help="the reference artifact to write; FILE.engine.json is written beside it")
    for command in (prepare, run):
        command.add_argument("--output", type=Path, help=f"environment directory; default: REGEN_ENGINES_DIR or {OUTPUT} at the repository root")
    exports = run.add_mutually_exclusive_group()
    exports.add_argument("--export-elements", action="store_true", help="sysml-v2-pilot: export the whole file as element payloads")
    exports.add_argument("--export-root", metavar="NAME", help="sysml-v2-pilot: export a named root as identity/payload records like %export")
    options = parser.parse_args(arguments)
    try:
        engines = load_pins(options.root)
    except (Refusal, OSError, ValueError, KeyError, TypeError) as error:
        print(f"refused: engine pins are not well formed: {error}", file=sys.stderr)
        return 1
    if options.command == "list":
        for name, engine in engines.items():
            print(f"{name}: {engine['version']}, {engine['kind']}, {len(engine['artifacts'])} artifacts, {sum(artifact['bytes'] for artifact in engine['artifacts'])} bytes; origin {engine['origin']}")
        return 0
    output = (options.output or default_output(options.root)).absolute()
    try:
        if options.command == "prepare":
            unknown = sorted(set(options.engine or ()) - set(engines))
            require(not unknown, f"unknown engine {unknown[:1]}; pinned: {', '.join(engines)}")
            failed = False
            for name, engine in engines.items():
                if options.engine and name not in options.engine:
                    continue
                try:
                    if (output / name).exists():
                        receipt = verify_environment(engine, output / name)
                        print(f"{name}: verified {len(receipt['artifacts'])} artifacts in {output / name}; no network used")
                    else:
                        require(not options.offline, f"{name}: not prepared in {output}; run without --offline to download its pinned artifacts")
                        count, size = prepare_engine(engine, output, download)
                        print(f"{name}: prepared from {count} artifacts, {size} bytes, in {output / name}")
                except (Refusal, OSError) as error:
                    failed = True
                    print(f"refused: {error if isinstance(error, Refusal) else f'{name}: {type(error).__name__}: {error}'}", file=sys.stderr)
            return 1 if failed else 0
        require(options.engine in engines, f"unknown engine {options.engine}; pinned: {', '.join(engines)}")
        engine, directory = engines[options.engine], output / options.engine
        require(directory.is_dir(), f"{options.engine}: not prepared in {output}; run: python3 scripts/reference_engines.py prepare --engine {options.engine}")
        require(not (options.export_elements or options.export_root) or (options.engine == "sysml-v2-pilot" and not options.show),
                "element export applies only to sysml-v2-pilot without --show")
        receipt = verify_environment(engine, directory)
        source = options.input.resolve(strict=True)
        require(source.is_file() and source.stat().st_size <= MAX_OUTPUT and not options.result.exists(), "the input is a bounded regular file and the result is a new file")
        resources = {"needs-configuration": options.needs_config.resolve(strict=True)} if options.needs_config else {}
        if options.needs_project:
            require(options.engine == "sphinx-needs" and not resources, "--needs-project replaces --needs-config for sphinx-needs")
            resources = {"project-manifest": ROOT / "crates/regen-formats/tests/upstream-requirements/sphinx-needs/files.json",
                         "needs-configuration": options.needs_project}
        with tempfile.TemporaryDirectory(prefix="regen-engine-") as temporary:
            data, code, messages = run_engine(engine, directory, source, resources, options.show, Path(temporary), options.export_elements, options.export_root)
            messages = scrub(messages, temporary, source.parent, directory, ROOT, Path.home())
        require(len(data) <= MAX_OUTPUT, f"{options.engine}: output exceeds the bound")
        record = {"format": ARTIFACT_FORMAT, "engine": options.engine, "version": engine["version"], "origin": engine["origin"], "environment": {key: receipt[key] for key in ("pins_sha256", "python", "tool", "java") if key in receipt},
                  "input": {"bytes": source.stat().st_size, "sha256": file_sha256(source)}, "resources": {role: {"bytes": path.stat().st_size, "sha256": file_sha256(path)} for role, path in resources.items()},
                  "output": {"bytes": len(data), "sha256": sha256(data)}, "exit": code, "messages": messages.strip().splitlines()[:50]}
        if options.export_elements or options.export_root:
            form = ["--export-root", options.export_root] if options.export_root else ["--export-elements"]
            input_name = source.relative_to(ROOT).as_posix() if source.is_relative_to(ROOT) else source.name
            record["command"] = ["python3", "scripts/reference_engines.py", "run", options.engine, input_name,
                                 *form, "--result", options.result.name]
        if code != 0 or not data:
            print(f"refused: {options.engine}: the engine wrote no reference (exit {code}): {' | '.join(record['messages'][:3])}", file=sys.stderr)
            if options.engine in {"reqif", "sphinx-needs"} and code == SPECIMEN_REJECTED:
                return SPECIMEN_REJECTED
            return 1
        options.result.parent.mkdir(parents=True, exist_ok=True)
        with options.result.open("xb") as stream:
            stream.write(data)
        Path(str(options.result) + ".engine.json").write_text(json.dumps(record, indent=1) + "\n", encoding="utf-8")
        print(f"{options.engine}: wrote {options.result} ({len(data)} bytes, sha256 {record['output']['sha256']}); state --reference-origin '{engine['origin']}'")
        return 0
    except (Refusal, OSError, subprocess.SubprocessError, UnicodeError, StopIteration) as error:
        print(f"refused: {error if isinstance(error, Refusal) else f'{type(error).__name__}: {error}'}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
