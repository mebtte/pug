"""Private Netplan file transactions. Bundled in Pug, executed via isolated Python."""
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import time

try:
    import yaml
except ImportError:
    yaml = None


class Failure(Exception):
    """Only fixed error codes cross the helper boundary, never configuration data."""


def require(condition, reason="config"):
    if not condition:
        raise Failure(reason)


def command(*argv, reason="service", timeout=8):
    result = subprocess.run(argv, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
                            stderr=subprocess.DEVNULL, timeout=timeout)
    require(result.returncode == 0, reason)


def sources(root):
    # Later directories shadow files with the same name. Remaining files merge by name.
    paths = {}
    for subdir in ("lib", "etc", "run"):
        for path in (root / subdir / "netplan").glob("*.yaml"):
            paths[path.name] = path
    return {paths[key]: paths[key].read_bytes() for key in sorted(paths)}


def replace_file(path, data):
    if data is None:
        path.unlink(missing_ok=True)
        return
    path.parent.mkdir(mode=0o755, parents=True, exist_ok=True)
    with tempfile.NamedTemporaryFile(dir=path.parent, delete=False) as tmp:
        try:
            tmp.write(data)
            tmp.flush()
            os.fsync(tmp.fileno())
            os.replace(tmp.name, path)
        finally:
            Path(tmp.name).unlink(missing_ok=True)


def parse_yaml(data):
    # Netplan parses scalars itself. Keep SSIDs like "on", "001" and MAC addresses intact.
    return yaml.load(data, Loader=yaml.BaseLoader) or {}


def edit_wifis(data, wifis, name):
    # Keep byte-for-byte unrelated interface definitions and cloud-init headers.
    text = data.decode()
    expanded = (yaml.tokens.AliasToken, yaml.tokens.AnchorToken, yaml.tokens.TagToken)
    require(not any(isinstance(t, expanded) for t in yaml.scan(text)))
    node = yaml.compose(text, Loader=yaml.BaseLoader)
    for key in ("network", "wifis"):
        node = next(value for k, value in node.value if k.value == key)
    # Ordinary additions and removals only need to update access-points.
    # Adding or forgetting the last profile also changes the containing mapping.
    for key in (name, "access-points"):
        child = next((v for k, v in node.value if k.value == key), None)
        if key not in wifis or child is None:
            break
        node, wifis = child, wifis[key]
    start, end = node.start_mark, node.end_mark
    if node.flow_style:
        block = json.dumps(wifis, ensure_ascii=False)
    else:
        lines = yaml.safe_dump(wifis, sort_keys=False, allow_unicode=True,
                               width=4096).splitlines()
        block = ("\n" + " " * start.column).join(lines) + "\n" + " " * end.column
    return (text[:start.index] + block + text[end.index:]).encode()


def generator():
    # Netplan 1.2 split the generator into configure and a systemd generator.
    # Invoke the renderer directly for staging: some CLI versions also reload
    # the live system manager even with --root-dir.
    for binary in ("/usr/libexec/netplan/configure", "/usr/libexec/netplan/generate",
                   "/lib/netplan/generate"):
        if os.access(binary, os.X_OK):
            return binary
    raise Failure("packages")


def validate(plan, tmp):
    command(generator(), "--root-dir", tmp, reason="config")
    if plan.profiles:
        conf = Path(tmp) / f"run/netplan/wpa-{plan.name}.conf"
        require(conf.is_file() and "ctrl_interface=/run/wpa_supplicant" in
                conf.read_text().splitlines(), "control")


def commit(plan, changes, activate):
    if not changes:
        return activate()
    # Validate the prospective system, including existing routes and other devices,
    # before publishing any changes. Suppress generator diagnostics containing secrets.
    with tempfile.TemporaryDirectory(dir=plan.root / "run") as tmp:
        for path, data in {**plan.original, **changes}.items():
            replace_file(Path(tmp) / path.relative_to(plan.root), data)
        validate(plan, tmp)
    original = sources(plan.root)
    require(original == plan.original, "conflict")
    previous = {}
    try:
        for path, data in changes.items():
            require(not path.is_symlink())
            replace_file(path, data)
            previous[path] = original.get(path)
        command("netplan", "generate", reason="config")
        return activate()
    except Exception:
        # Restore the boot configuration on a rejected password or apply failure.
        for path, data in previous.items():
            require((path.read_bytes() if path.exists() else None) == changes[path], "conflict")
            replace_file(path, data)
        if previous:
            command("netplan", "generate", reason="config")
        raise
