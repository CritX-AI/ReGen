# SPDX-License-Identifier: Apache-2.0
"""Run the checkout's first-use examples in one native shell session."""

import argparse
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
from uuid import uuid4


ROOT = Path(__file__).resolve().parents[1]
PLATFORMS = {"linux": "sh", "macos": "sh", "windows": "powershell"}
EXAMPLES = {
    "README.md": {
        "Quickstart": "sh powershell sh powershell text sh powershell text",
        "Trace a result to its source": "shell text",
    },
    "docs/start.md": {
        "Install": "sh powershell text",
        "Convert a file": "sh powershell text",
        "Read what it wrote": "text sh text powershell text",
    },
}
# These examples overwrite these paths. Preserve existing user files by moving them aside.
OUTPUTS = ("input.json", "out", "trip", "measured", "explored", "again")
FENCE = re.compile(rb"^```([^\r\n]*)\r?\n(.*?)^```\r?$", re.M | re.S)


def examples(platform):
    blocks = []
    for page, sections in EXAMPLES.items():
        chapters = re.split(rb"^## ([^\r\n]+)\r?$", (ROOT / page).read_bytes(), flags=re.M)
        for heading, shape in sections.items():
            location = f"{page}: {heading}"
            match = [body for title, body in zip(chapters[1::2], chapters[2::2])
                     if title == heading.encode()]
            # Exercise the checkout install, not the alternative downloads or container.
            body = match[0] if len(match) == 1 else b""
            if page == "docs/start.md" and heading == "Install":
                body = body.split(b"\n### ", 1)[0]
            parsed = FENCE.findall(body)
            if [kind for kind, _ in parsed] != shape.encode().split() or any(
                not body.strip() for _, body in parsed
            ):
                raise ValueError(f"{location}: expected these fences in order: {shape}")
            for index, (kind, commands) in enumerate(parsed):
                if kind not in (b"shell", PLATFORMS[platform].encode()):
                    continue
                # A text block applies to the preceding shell alternatives, if any.
                next_block = index + 1
                if next_block < len(parsed) and parsed[next_block][0] == b"powershell":
                    next_block += 1
                expected = b""
                if next_block < len(parsed) and parsed[next_block][0] == b"text":
                    expected = parsed[next_block][1]
                blocks.append((location, commands, expected))
    return blocks


def mentioned_files(expected):
    for line in expected.decode("utf-8").splitlines():
        _, found, installed = line.partition("Installed ")
        if found:
            first, *rest = re.split(r", | and ", installed.removesuffix("."))
            path = ROOT / first
            yield path
            yield from (path.parent / name for name in rest)
        digest = re.fullmatch(r"[0-9a-f]{64} [ *](.+)", line)
        if digest:
            yield ROOT / digest[1]


def checkout_paths(scratch):
    paths = set()
    for directory, dirs, files in os.walk(ROOT, followlinks=False):
        if Path(directory) == ROOT:
            dirs[:] = [name for name in dirs if name not in {".git", "target", scratch.name}]
        paths.update(Path(directory) / name for name in dirs + files)
    return paths


def shell_script(blocks, marker, powershell):
    if powershell:
        script = (b"[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)\n"
                  b"$ErrorActionPreference = 'Stop'\n"
                  b"[Console]::WriteLine($PSVersionTable.PSVersion.ToString())\n")
        proceed = b"if ([Console]::ReadLine() -ne 'continue') { exit 1 }\n"
    else:
        script = b"printf '%s\\n' ready\n"
        proceed = b"IFS= read -r reply && [ \"$reply\" = continue ] || exit 1\n"
    for _, commands, _ in blocks:
        # The documented examples use one complete command per line. Keep those
        # bytes intact; separate commands only to collect their exit statuses.
        for command in commands.splitlines(keepends=True):
            if powershell:
                script += (b"$global:LASTEXITCODE = 0\ntry {\n" + command
                           + b"$firstUseStatus = if ($?) { 0 } elseif ($LASTEXITCODE) { $LASTEXITCODE } else { 1 }\n"
                           + b"} catch { [Console]::Error.WriteLine($_); $firstUseStatus = 1 }\n"
                           + b"[Console]::WriteLine('" + marker + b"' + $firstUseStatus)\n"
                           + b"if ($firstUseStatus -ne 0) { exit $firstUseStatus }\n")
            else:
                script += (command + b"first_use_status=$?\n"
                           + b"printf '" + marker + b"%s\\n' \"$first_use_status\"\n"
                           + b"[ \"$first_use_status\" -eq 0 ] || exit \"$first_use_status\"\n")
        script += proceed
    return script


def read_result(pipe, marker):
    output = bytearray()
    for line in pipe:
        before, token, status = line.rpartition(marker)
        if token:
            output.extend(before)
            return int(status), bytes(output)
        output.extend(line)
    return None, bytes(output)


def compare_blocks(session, blocks, marker):
    passed = True
    for location, commands, expected in blocks:
        print(location)
        actual = b""
        running = True
        for command in commands.splitlines():
            if running:
                status, output = read_result(session.stdout, marker)
                actual += output
                result = "ok" if status == 0 else f"exit {status}" if status is not None else "no status"
                running = status == 0
            else:
                result = "not run"
            print(f"  {result}: {command.decode('utf-8')}")
        expected = expected.replace(b"\r\n", b"\n")
        actual = actual.replace(b"\r\n", b"\n")
        if expected != actual:
            for label, output in (("Expected", expected), ("Actual", actual)):
                print(f"  {label}:")
                for line in output.splitlines(keepends=True):
                    print(f"    {line.decode('utf-8', errors='backslashreplace')!r}")
                if not output:
                    print("    (no stdout)")
            passed = False
        for path in sorted(set(mentioned_files(expected))):
            if not path.is_file():
                print(f"  Missing file: {os.path.relpath(path, ROOT)}")
                passed = False
        if not running:
            return False
        session.stdin.write(b"continue\n")
        session.stdin.flush()
    return passed


def run(blocks, executable, powershell, scratch):
    env = os.environ.copy()
    env.pop("CARGO_TARGET_DIR", None)
    marker = f"first-use-{uuid4().hex}:".encode()
    source = scratch / "commands"
    source.write_bytes(shell_script(blocks, marker, powershell))
    if powershell:
        env["REGEN_FIRST_USE_SCRIPT"] = str(source)
        args = ["-NoLogo", "-NoProfile", "-NonInteractive", "-Command",
                "& ([scriptblock]::Create([IO.File]::ReadAllText($env:REGEN_FIRST_USE_SCRIPT)))"]
    else:
        args = [str(source)]
        version = subprocess.run([executable, "--version"], env=env, cwd=ROOT, stdin=subprocess.DEVNULL,
                                 stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)
        lines = version.stdout.splitlines()
        if not lines and Path(executable).resolve().name == "dash" and shutil.which("dpkg-query"):
            version = subprocess.run(["dpkg-query", "-W", "dash"], stdout=subprocess.PIPE, text=True)
            lines = version.stdout.splitlines()
        print(f"Shell: {Path(executable).name} ({lines[0] if lines else 'version not reported'})", flush=True)
    with subprocess.Popen([executable, *args], cwd=ROOT, env=env,
                          stdin=subprocess.PIPE, stdout=subprocess.PIPE) as session:
        try:
            ready = session.stdout.readline()
            if powershell:
                print(f"Shell: {Path(executable).name} ({ready.decode('utf-8').strip()})", flush=True)
            passed = bool(ready) and compare_blocks(session, blocks, marker)
        finally:
            session.stdin.close()
        return session.wait() == 0 and passed


def clean_run(blocks, executable, powershell):
    scratch = Path(tempfile.mkdtemp(prefix=".first-use-", dir=ROOT))
    saved = []
    before = None
    try:
        for name in OUTPUTS:
            path = ROOT / name
            if os.path.lexists(path):
                path.replace(scratch / name)
                saved.append(name)
        before = checkout_paths(scratch)
        return run(blocks, executable, powershell, scratch)
    finally:
        try:
            if before is not None:
                added = checkout_paths(scratch) - before
                for path in added:
                    if path.parent in added:
                        continue
                    if path.is_dir() and not path.is_symlink():
                        shutil.rmtree(path)
                    else:
                        path.unlink()
        finally:
            for name in saved:
                try:
                    (scratch / name).replace(ROOT / name)
                except OSError as error:
                    raise OSError(f"cannot restore {name}; originals left in {scratch}") from error
            shutil.rmtree(scratch)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--list", action="store_true", help="print the examples without running them")
    parser.add_argument("--platform", choices=PLATFORMS, help="choose a platform for --list")
    args = parser.parse_args()
    if args.platform and not args.list:
        parser.error("--platform requires --list")
    platform = args.platform or {"darwin": "macos", "win32": "windows"}.get(sys.platform, sys.platform)
    if platform not in PLATFORMS:
        parser.error(f"unsupported platform: {platform}")
    try:
        blocks = examples(platform)
    except (OSError, ValueError) as error:
        print(error, file=sys.stderr)
        return 2
    if args.list:
        for location, commands, expected in blocks:
            sys.stdout.buffer.write(f"{location}\n```{PLATFORMS[platform]}\n".encode() + commands
                                    + b"```\n```text\n" + expected + b"```\n")
        return 0

    powershell = platform == "windows"
    shells = ["powershell.exe"] if powershell else ["sh"]
    if powershell and (pwsh := shutil.which("pwsh.exe")):
        shells.append(pwsh)
    passed = True
    for shell in shells:
        executable = shutil.which(shell)
        try:
            if executable is None:
                raise OSError(f"required shell not found: {shell}")
            passed = clean_run(blocks, executable, powershell) and passed
        except OSError as error:
            print(error, file=sys.stderr)
            passed = False
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main())
