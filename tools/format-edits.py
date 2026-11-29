"""Format Rust and QML files written by an agent tool call."""

import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile

FORMATS = {
    ".rs": (("rustfmt",), ("--emit", "stdout")),
    ".qml": (("qmlformat", "qmlformat-qt6"), ("--inplace",)),
}


def source_file(root, path):
    path = Path(path)
    if path.suffix not in FORMATS or path.is_symlink():
        return None
    path = path.resolve()
    return path if path.is_relative_to(root) and path.is_file() else None


def snapshot(root):
    paths = subprocess.check_output(
        ["git", "ls-files", "-z", "--cached", "--others", "--exclude-standard"],
        cwd=root,
    )
    files = {}
    for name in paths.split(b"\0"):
        path = source_file(root, root / os.fsdecode(name))
        if path is not None:
            files[str(path)] = hashlib.sha256(path.read_bytes()).hexdigest()
    return files


def edited_paths(event, root, cwd):
    tool = event["tool_name"]
    inputs = event["tool_input"]
    if tool == "Bash":
        identity = "\0".join((str(root), event["session_id"], event["tool_use_id"]))
        key = hashlib.sha256(identity.encode()).hexdigest()
        directory = snapshot_directory()
        before = directory / key
        if event["hook_event_name"] == "PreToolUse":
            before.write_text(json.dumps(snapshot(root)))
            return []
        if not before.is_file():
            return []
        previous = json.loads(before.read_text())
        before.unlink()
        return [path for path, digest in snapshot(root).items() if previous.get(path) != digest]

    if tool == "apply_patch":
        names = re.findall(
            r"^\*\*\* (?:Add File: |Update File: |Move to: )(.+)$",
            inputs.get("command", ""),
            re.MULTILINE,
        )
        return [cwd / name for name in names]

    path = inputs.get("file_path")
    return [cwd / path] if path else []


def snapshot_directory():
    directory = Path(tempfile.gettempdir()) / f"fluo-format-{os.getuid()}"
    directory.mkdir(mode=0o700, exist_ok=True)
    if directory.is_symlink():
        raise RuntimeError(f"Unsafe hook snapshot directory: {directory}")
    metadata = directory.stat()
    if metadata.st_uid != os.getuid() or metadata.st_mode & 0o077:
        raise RuntimeError(f"Unsafe hook snapshot directory: {directory}")
    return directory


def main():
    event = json.load(sys.stdin)
    cwd = Path(event["cwd"]).resolve()
    root = Path(subprocess.check_output(
        ["git", "rev-parse", "--show-toplevel"], cwd=cwd, text=True,
    ).strip()).resolve()
    errors = []
    files = {source_file(root, path) for path in edited_paths(event, root, cwd)}
    for path in sorted(files - {None}):
        names, args = FORMATS[path.suffix]
        formatter = next((found for name in names if (found := shutil.which(name))), None)
        if formatter is None:
            errors.append(f"{path.relative_to(root)}: install {names[0]} to enable formatting")
            continue
        if path.suffix == ".rs":
            # Stdin keeps rustfmt from rewriting sibling modules.
            original = path.read_bytes()
            result = subprocess.run(
                [formatter, *args], cwd=root, input=original, capture_output=True,
            )
            if result.returncode == 0 and original != result.stdout and path.read_bytes() == original:
                path.write_bytes(result.stdout)
        else:
            result = subprocess.run([formatter, *args, str(path)], cwd=root, capture_output=True)
        if result.returncode:
            detail = (result.stderr or result.stdout).decode(errors="replace").strip()
            errors.append(f"{path.relative_to(root)}: {names[0]} failed\n{detail}")
    if errors:
        print(json.dumps({"systemMessage": "\n".join(errors)}))


if __name__ == "__main__":
    main()
