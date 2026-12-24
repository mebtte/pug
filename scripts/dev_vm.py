"""Send a bounded build context to an Ubuntu development VM."""

import os
import re
import subprocess
from pathlib import Path

VM = os.environ.get("VM", "pug-dev")
CACHE = ".cache/pug-dev"
TARGET = f"{CACHE}/target"
FORWARD = "127.0.0.1:19528:127.0.0.1:9527"


def sources(release=False):
    # An allowlist keeps local credentials, databases and build caches on the Mac.
    files = [Path(name) for name in (
        "Cargo.toml", "Cargo.lock", "build.rs", "config.example.toml", "src/cli/install/pug.service",
        "src/tasks/storage/schema.sql",
    )]
    for root, glob in (("src", "*.rs"), ("tests", "*.rs"), ("migrations", "*.sql"), ("src/network/netplan", "*.py")):
        files.extend(Path(root).rglob(glob))
    if release:
        files.extend(Path("web/dist").rglob("*"))
    return {p: p.stat().st_mtime_ns for p in files if p.is_file() and not p.is_symlink()}


def ssh(command, *options):
    return ["ssh", "-o", "ExitOnForwardFailure=yes", *options, VM, command]


def remote(command):
    return subprocess.check_output(ssh(command, "-n"), text=True).strip()


def workspace():
    # Allocate a fresh directory on file removal, so stale modules and migrations
    # can never affect the build. Cargo dependencies stay in a separate cache.
    directory = remote(f"umask 077; mkdir -p {CACHE} && mktemp -d {CACHE}/src.XXXXXXXX")
    if not re.fullmatch(r"\.cache/pug-dev/src\.[A-Za-z0-9]{8}", directory):
        raise SystemExit("Unexpected workspace returned by the VM")
    return directory


def compile_remote(directory, files, task):
    names = b"\0".join(os.fsencode(path) for path in files)
    subprocess.run(
        ["rsync", "-cpt", "--files-from=-", "--from0", "./", f"{VM}:{directory}/"],
        input=names, check=True,
    )
    cargo = {
        "test-linux": "test --locked",
        "release": "build --locked --release",
        "debug": "build --locked",
    }[task]
    # Both debug and optimized VM builds use the local development channel.
    command = (
        f'cd {directory} && export PATH="$HOME/.cargo/bin:$PATH" '
        f'CARGO_TARGET_DIR="$HOME/{TARGET}" && unset GITHUB_ACTIONS PUG_VERSION && cargo {cargo}'
    )
    subprocess.run(ssh(command, "-n"), check=True)


def build_release(deploy):
    arch = {"x86_64": "amd64", "aarch64": "arm64"}.get(remote("uname -m"))
    if not arch:
        raise SystemExit("Expected an amd64 or arm64 Ubuntu VM")
    compile_remote(workspace(), sources(release=True), "release")
    artifact = f"build/pug-linux-{arch}"
    Path("build").mkdir(exist_ok=True)
    subprocess.run(["rsync", "-pt", f"{VM}:{TARGET}/release/pug", artifact], check=True)
    print(f"Built {artifact}", flush=True)
    if deploy:
        subprocess.run(ssh(f"exec sudo ./{TARGET}/release/pug install", "-t"), check=True)
