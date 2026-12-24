"""Exercise the one-time layout upgrade on a clean, disposable systemd VM."""

import hashlib
import json
from pathlib import Path
import shutil
import socket
import subprocess
import sys
import time

from restore_backup import stopped_backup
from restore_tasks import ARTIFACT, TaskProbe
from restore_test import (CLI, LOCAL, PROGRAM, ROOT, SERVICE, UNITS, check_isolation,
                          check_network, purge, require_empty_host, run)

OLD = Path("/usr/local/lib/pug/pug")
BACKUP = OLD.parent / "backup"


def reject_new_unit(installer):
    # Fail only the trial service. Rollback must recover the active old unit,
    # its CLI and local databases before another install is attempted.
    drop_in = UNITS / f"{SERVICE}.d"
    drop_in.mkdir()
    guard = drop_in / "rollback.conf"
    try:
        guard.write_text(f"[Unit]\nAssertPathExists=!{PROGRAM}/pug\n")
        attempt = subprocess.run([installer, "install"], capture_output=True)
        assert attempt.returncode and SERVICE.encode() in attempt.stderr, attempt.stderr
    finally:
        guard.unlink(missing_ok=True)
        drop_in.rmdir()
        run("systemctl", "daemon-reload")
    assert CLI.readlink() == OLD and not PROGRAM.exists() and not LOCAL.exists()
    assert not any((ROOT / name).exists() for name in ("cache", "backup"))
    run("systemctl", "is-active", "--quiet", SERVICE)
    run(CLI, "start")


def stage_update(binary):
    # Reproduce the old updater's on-disk handoff using local test builds.
    # Its service still starts the new executable from the old path.
    version = run(OLD, "--version").decode().split()[1]
    shutil.copyfile(OLD, BACKUP / "pug")
    (BACKUP / "pug").chmod(0o755)
    metadata = {"version": version, "sha256": hashlib.sha256(OLD.read_bytes()).hexdigest()}
    (BACKUP / "previous.json").write_text(json.dumps(metadata))
    candidate = BACKUP / "candidate"
    shutil.copyfile(binary, candidate)
    candidate.chmod(0o755)
    candidate.replace(OLD)
    run(CLI, "restart")
    return metadata


def exercise(legacy, binary):
    require_empty_host()
    with socket.socket() as listener:
        listener.bind(("127.0.0.1", 0))
        port = listener.getsockname()[1]
    credentials = run(legacy, "install", "--port", str(port), "--base-path", "/restore/")
    assert CLI.readlink() == OLD
    probe = TaskProbe(port, credentials, (time.localtime().tm_wday + 3) % 7 + 1)
    history = probe.execute()
    profiles = check_network(probe)
    for name in profiles:
        probe.request("network/wifi", {"name": name, "action": "reconnect",
                      "enabled": False, "minutes": 15}, expected=204)
    # Keep a real old-format backup for the clean-host compatibility check.
    task_id = probe.request(probe.task)["id"]
    run(CLI, "stop")
    archive = stopped_backup(CLI, task_id, probe.definition)
    run(CLI, "start")
    previous = stage_update(binary)
    probe.check_local_run(history)
    assert not LOCAL.exists()
    reject_new_unit(CLI)
    probe.check_local_run(history)
    assert json.loads((BACKUP / "previous.json").read_text()) == previous
    # A damaged link must not change which database the old unit opens.
    CLI.unlink()
    run(OLD, "restart")
    probe.check_local_run(history)
    run(OLD, "install")
    check_isolation()
    for command in ("install", "restart"):
        run(CLI, command)
        probe.check_local_run(history)
        assert check_network(probe, profiles) == profiles
    saved = ROOT / "backup/legacy"
    assert json.loads((saved / "previous.json").read_text()) == previous
    assert hashlib.sha256((saved / "pug").read_bytes()).hexdigest() == previous["sha256"]
    purge()
    ARTIFACT.unlink()
    run("tar", "-C", "/opt", "-xzpf", "-", input=archive)
    run(binary, "install")
    check_isolation()
    probe.request("session", expected=401)
    probe.sign_in()
    task = probe.request(probe.task)
    assert task["plans"] == probe.definition["plans"] and task["last"] is None
    assert not probe.request("tasks/runs")
    assert check_network(probe) == profiles
    purge()
    print("Pug layout upgrade test passed")


if __name__ == "__main__":
    if len(sys.argv) != 3:
        raise SystemExit("Usage: python3 scripts/restore_upgrade.py /path/to/legacy /path/to/pug")
    exercise(*(Path(p).resolve(strict=True) for p in sys.argv[1:]))
