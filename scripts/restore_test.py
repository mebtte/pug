"""Exercise the real installer on a clean, disposable Linux systemd VM."""

from contextlib import closing
import gzip
import json
import os
from pathlib import Path
import socket
import sqlite3
import subprocess
import sys
import time

from restore_backup import BackupProbe, stopped_backup
from restore_logs import LogProbe, RunLogProbe, check_command, check_worker_log
from restore_reboot import RebootProbe
from restore_tasks import ARTIFACT, RootProbe, TaskProbe, WorkerProbe
from restore_traffic import TrafficProbe

ROOT = Path("/opt/pug")
CLI = Path("/usr/local/bin/pug")
PROGRAM = ROOT / "bin"
UNITS = Path("/etc/systemd/system")
SERVICE = "pug.service"
WORKSPACE = ARTIFACT.parent
PRIVATE = Path("/var/lib/private/pug-task")
LOCAL = ROOT / "local"
RUN_DB = LOCAL / "task-runs.db"
SESSIONS = LOCAL / "sessions.db"
UPDATE = ROOT / "cache/web-update.json"
LEGACY = [Path("/usr/local/lib/pug"), Path("/var/cache/pug"), Path("/var/lib/pug")]
HOST_FILES = [CLI, PROGRAM, ROOT / "backup", ROOT / "cache", UNITS / SERVICE, LOCAL, *LEGACY]


def run(*args, input=None):
    return subprocess.run(args, input=input, stdout=subprocess.PIPE, check=True).stdout


def require_empty_host():
    # This test purges its own fixture. Refuse existing installations, including
    # dangling links, leftover data and services managed outside /etc.
    if sys.platform != "linux" or os.geteuid() != 0 or not __debug__:
        raise SystemExit("Run with python3 as root on a disposable Linux VM")
    for path in [ROOT, WORKSPACE, PRIVATE, UNITS / f"{SERVICE}.d", *HOST_FILES]:
        if os.path.lexists(path):
            raise SystemExit(f"Expected a clean VM, found {path}")
    for path in [Path("/etc/passwd"), Path("/etc/group")]:
        if any(line.startswith("pug-task:") for line in path.read_text().splitlines()):
            raise SystemExit(f"Expected a free dynamic user name in {path}")
    state = subprocess.run(["systemctl", "show", "-p", "LoadState", "--value", SERVICE],
                           stdout=subprocess.PIPE)
    if state.stdout.strip() != b"not-found":
        raise SystemExit(f"Expected an unused unit name: {SERVICE}")


def fail_service_install(binary, *options):
    # Inject a real systemd activation failure after the installer writes the unit.
    drop_in = UNITS / f"{SERVICE}.d"
    drop_in.mkdir()
    guard = drop_in / "rollback.conf"
    try:
        guard.write_text(f"[Unit]\nAssertPathExists=!{ROOT}/config.toml\n")
        attempt = subprocess.run([binary, "install", *options], capture_output=True)
        assert attempt.returncode and SERVICE.encode() in attempt.stderr, attempt.stderr
    finally:
        guard.unlink(missing_ok=True)
        drop_in.rmdir()
        run("systemctl", "daemon-reload")


def check_isolation():
    assert CLI.readlink() == PROGRAM / "pug"
    assert not any(os.path.lexists(p) for p in LEGACY)
    for path in [LOCAL, ROOT / "backup", ROOT / "cache", RUN_DB, SESSIONS]:
        meta = path.lstat()
        assert meta.st_uid == 0 and meta.st_mode & 0o077 == 0, path
    # The CLI remains executable after extracting a private backup and installing.
    run("systemd-run", "--wait", "--pipe", "--collect", "--quiet", "--uid=nobody",
        "--", "/bin/sh", "-eu", input=b"""
        test "$(id -u)" != 0
        /usr/local/bin/pug --version
        test ! -r /opt/pug/config.toml
        test ! -r /opt/pug/data/pug.db
        for db in /opt/pug/local/task-runs.db /opt/pug/local/sessions.db; do
            test ! -r "$db"
            test ! -r "$db-wal"
            test ! -r "$db-shm"
        done
        test ! -r /var/lib/pug-task/restore-probe
        """)


def check_portable():
    # Check only the portable data. An installed host also keeps its own files here.
    data = ROOT / "data"
    assert data.is_dir() and not data.is_symlink()
    actual = {p.name for p in data.iterdir()}
    assert actual == {"pug.db"}, actual
    for path in [ROOT / "config.toml", *data.iterdir()]:
        assert path.is_file() and not path.is_symlink(), path
    # Read only the stopped main file, without creating a new journal or WAL.
    uri = (data / "pug.db").as_uri() + "?mode=ro&immutable=1"
    with closing(sqlite3.connect(uri, uri=True)) as db:
        tables = {name for name, in db.execute("SELECT name FROM sqlite_master WHERE type='table'")}
        assert tables == {"_sqlx_migrations", "administrator", "sqlite_sequence", "task"}, tables


def local_bytes(db):
    # The local databases may still have committed pages in their own WAL.
    wal = db.with_suffix(".db-wal")
    return db.read_bytes() + (wal.read_bytes() if wal.is_file() else b"")


def check_archive(probe, archive):
    token = probe.cookie.split("=", 1)[1].encode("ascii")
    digest = bytes.fromhex(run("sha256sum", input=token).split()[0].decode("ascii"))
    marker = probe.output.strip().encode("ascii")
    sessions, runs = local_bytes(SESSIONS), local_bytes(RUN_DB)
    assert digest in sessions and digest not in runs and digest not in archive
    assert marker in runs and marker not in sessions and marker not in archive
    assert all(token not in data for data in (sessions, runs, archive))


def purge():
    run(CLI, "uninstall", "--purge", input=b"y\n")
    assert not any(os.path.lexists(p) for p in [ROOT, *HOST_FILES])


def check_uninstall_busy(*options):
    attempt = subprocess.run([CLI, "uninstall", *options], input=b"y\n",
                             capture_output=True, timeout=30)
    assert attempt.returncode > 0 and b"tasks are still running" in attempt.stderr, attempt


def deletion_rows(task_id):
    # Read both live databases through SQLite so committed WAL pages are included.
    uri = (ROOT / "data/pug.db").as_uri() + "?mode=ro"
    with closing(sqlite3.connect(uri, uri=True)) as db:
        db.execute("ATTACH DATABASE ? AS history", (RUN_DB.as_uri() + "?mode=ro",))
        task = db.execute("SELECT task_key, definition FROM task WHERE id=?", (task_id,)).fetchone()
        runs = db.execute("SELECT task_key, id, output FROM history.task_run WHERE task_id=?",
                          (task_id,)).fetchall()
        return task, runs


def check_delete_recovery(probe, task, lookup):
    task_id, run_id = task["id"], task["last"]["id"]
    # Keep the failure in place until the service stops, so only startup can finish cleanup.
    with closing(sqlite3.connect(RUN_DB.as_uri() + "?mode=rw", uri=True, isolation_level=None)) as db:
        db.execute(f"""CREATE TRIGGER block_cleanup BEFORE DELETE ON task_run
                       WHEN OLD.id={run_id:d} BEGIN SELECT RAISE(ABORT, 'cleanup blocked'); END""")
        try:
            probe.request(f"tasks/{task_id}/delete", {"revision": task["revision"]}, expected=204)
            probe.check_deleted(task, lookup)
            marker, runs = deletion_rows(task_id)
            assert marker and marker[1] is None, marker
            assert runs == [(marker[0], run_id, "manual\n")], runs
            run(CLI, "stop")
            check_portable()
        finally:
            db.execute("DROP TRIGGER block_cleanup")
    run(CLI, "start")
    assert deletion_rows(task_id) == (None, [])
    probe.check_deleted(task, lookup)


def check_session_restore(binary, source, archive, day):
    # Restore account snapshots with equal revisions over the same local databases.
    credentials = run(binary, "install", "--port", str(source.port), "--base-path", "/restore/")
    local = TaskProbe(source.port, credentials, day)
    assert local.login != source.login
    assert local.request("session")["username"] == local.login["Username"]
    task_id = local.request(local.task)["id"]

    run(CLI, "stop")
    check_portable()
    snapshot = stopped_backup(CLI, task_id, local.definition)
    database = ROOT / "data/pug.db"
    original = run("tar", "-xzOf", "-", "pug/data/pug.db", input=snapshot)
    database.write_bytes(run("tar", "-xzOf", "-", "pug/data/pug.db", input=archive))
    run(CLI, "install")
    local.request("session", expected=401)
    source.sign_in()
    run(CLI, "install")
    assert source.request("session")["username"] == source.login["Username"]

    # Switching back must also retire the newer login and keep the old one revoked.
    run(CLI, "stop")
    check_portable()
    database.write_bytes(original)
    run(CLI, "start")
    source.request("session", expected=401)
    local.request("session", expected=401)
    local.sign_in()

    # Restore the exact account snapshot immediately after a CLI revocation.
    run(CLI, "reset-username", input=b"restore-admin\n")
    local.request("session", expected=401)
    run(CLI, "stop")
    check_portable()
    database.write_bytes(original)
    run(CLI, "start")
    local.request("session", expected=401)
    local.sign_in()
    # The host keeps the audit event when the portable account is restored.
    check_command(local, "auth", "重置管理员用户名")


def check_network(probe, configured=()):
    # Compare with live hardware. Restoring a server can change every interface.
    cards = {p.name for p in Path("/sys/class/net").iterdir() if p.name not in ("lo", "lo0")}
    result = probe.request("network")
    assert {i["name"] for i in result["interfaces"]} == cards
    assert isinstance(result["dns"], list)
    radios = {item["name"] for item in result["interfaces"] if item["kind"] == "wifi"}
    devices = probe.request("network/wifi")
    assert {d["name"] for d in devices} == radios
    for d in devices:
        minutes = 15 if d["name"] in configured else 60
        assert d["reconnect"]["minutes"] == minutes and not d["reconnect"]["enabled"]
        assert all("password" not in profile for profile in d["saved"])
    assert all(row["name"] in radios for row in probe.request("network/history")["items"])
    # This drill reuses the same VM. Compare persistent system settings while
    # the live association and Pug's local reconnect policy may change.
    return {
        d["name"]: (d["backend"], sorted((p["id"], p["ssid"], p["autoConnect"])
                                         for p in d["saved"]))
        for d in devices if not d["issue"]
    }


def run_fixture(binary):
    with socket.socket() as listener:
        listener.bind(("127.0.0.1", 0))
        port = listener.getsockname()[1]
    fail_service_install(binary, "--port", str(port))
    assert not any(os.path.lexists(p) for p in [ROOT, *HOST_FILES])
    traffic = TrafficProbe(RUN_DB)
    credentials = run(binary, "install", "--port", str(port), "--base-path", "/restore/")
    day = (time.localtime().tm_wday + 3) % 7 + 1
    probe = TaskProbe(port, credentials, day)
    # Seed a completed job without contacting the release service. The
    # progress endpoint must read only this host's private cache.
    version = probe.request("version")
    updates = version["updatesEnabled"]
    result = {"id": os.urandom(16).hex(), "version": version["version"], "state": "succeeded"}
    assert not UPDATE.exists()
    UPDATE.write_text(json.dumps(result))
    UPDATE.chmod(0o600)
    logs = LogProbe(probe, RUN_DB)
    # Change only the host-local interval. Keep reconnection disabled throughout
    # the restore drill so the VM retains its current network connections.
    profiles = check_network(probe)
    traffic.check(probe)
    for name in profiles:
        probe.request("network/wifi", {"name": name, "action": "reconnect",
                      "enabled": False, "minutes": 15}, expected=204)
    old_run = probe.execute()
    manual, lookup = probe.check_manual()
    run_logs = RunLogProbe(probe, RUN_DB, manual, lookup)
    root = RootProbe(probe)
    config_path = ROOT / "config.toml"
    defaults = config_path.read_bytes()
    assert defaults.count(b"\nusers = []\n") == 1
    config = defaults.replace(b"\nusers = []\n", b'\nusers = ["root"]\n')
    config_path.write_bytes(config)
    run(CLI, "restart")
    if updates:
        assert probe.request("update/status") == {"current": version["version"], "job": result}
    else:
        probe.request("update/status", expected=403)
    probe.check_local_run(old_run)
    logs.check_retained()
    run_logs.check_retained()
    check_command(probe, "system", "重启 Pug 服务")
    root.save()
    root.execute()
    assert check_network(probe, profiles) == profiles
    traffic.check(probe)
    run(CLI, "install")
    assert json.loads(UPDATE.read_text()) == result
    probe.check_local_run(old_run)
    logs.check_retained()
    run_logs.check_retained()
    check_command(probe, "system", "安装或修复 Pug", count=2)
    assert check_network(probe, profiles) == profiles
    traffic.check(probe)
    check_isolation()
    username = run(CLI, "username")
    reboot = RebootProbe(probe, day)
    run(CLI, "stop")
    check_portable()
    # Reject first-install overrides during repair and retain the saved settings.
    attempt = subprocess.run([CLI, "install", "--base-path", "/other/"], capture_output=True)
    assert attempt.returncode and b"config.toml" in attempt.stderr, attempt.stderr
    assert config_path.read_bytes() == config
    run(CLI, "install")
    probe.check_local_run(old_run)
    check_command(probe, "system", "安装或修复 Pug", result="failure")
    reboot.check()
    reboot.edit()
    run(CLI, "restart")
    reboot.check()
    probe.check_local_run(old_run)
    backup = BackupProbe(probe, CLI, SERVICE)
    task_id = probe.request(probe.task)["id"]
    check_command(probe, "system", "备份 Pug", count=3)
    run(CLI, "stop")
    check_portable()
    stopped = stopped_backup(CLI, task_id, probe.definition)
    check_portable()
    for snapshot in (backup.archive, stopped):
        archive = gzip.decompress(snapshot)
        assert result["id"].encode("ascii") not in archive
        check_archive(probe, archive)
        assert logs.marker.encode("ascii") not in archive
    old_output = probe.output
    old_lookup = probe.lookup
    purge()
    # Remove just the test artifact to simulate a fresh host. The backup
    # must carry the task definition without bringing its files back.
    assert ARTIFACT.read_bytes() == b"result\n"
    ARTIFACT.unlink()
    # Restore the live task's archive. Keep the stopped copy for the later
    # administrator and session checks across database replacements.
    run("tar", "-C", "/opt", "-xzpf", "-", input=backup.archive)
    assert {p.name for p in ROOT.iterdir()} == {"config.toml", "data"}
    check_portable()

    # A failed restore must keep the saved configuration and data for retry.
    with socket.socket() as busy:
        busy.bind(("127.0.0.1", port))
        busy.listen()
        attempt = subprocess.run([binary, "install"], capture_output=True)
        assert attempt.returncode and b"Cannot listen" in attempt.stderr
        assert not any(os.path.lexists(p) for p in HOST_FILES)
    traffic = TrafficProbe(RUN_DB)
    for installer in [binary, CLI]:
        run(installer, "install")
        assert not UPDATE.exists()
        if installer == binary:
            probe.request("session", expected=401)
            probe.request("update/status", expected=401)
            probe.request("logs", expected=401)
            probe.sign_in()
            if updates:
                assert probe.request("update/status") == {"current": version["version"], "job": None}
            logs.check_fresh()
            run_logs.check_fresh()
            logs = LogProbe(probe, RUN_DB)
            probe.request(old_lookup, expected=404)
            new_run = probe.execute()
            # The new run can reuse the numeric ID, but has a different request ID.
            probe.request(old_lookup, expected=404)
            manual, lookup = probe.check_manual(manual["id"])
            root.execute()
            assert probe.output != old_output
        else:
            probe.check_local_run(new_run)
        assert check_network(probe) == profiles
        traffic.check(probe)
        assert CLI.readlink() == PROGRAM / "pug"
        assert run(CLI, "username") == username
        assert config_path.read_bytes() == config
        reboot.check()
        backup.check_restored()
        run("systemctl", "is-active", "--quiet", SERVICE)
        run("systemctl", "is-enabled", "--quiet", SERVICE)
    check_isolation()
    check_delete_recovery(probe, manual, lookup)
    logs.check_retained()
    probe.check_local_run(new_run)
    worker = WorkerProbe(probe)
    # Retain the restored task but remove its authorization on this host.
    config_path.write_bytes(defaults)
    run(CLI, "restart")
    root.check_revoked()
    check_uninstall_busy()
    worker.check_restart()
    run(CLI, "stop")
    check_portable()
    check_uninstall_busy("--purge")
    assert run("systemctl", "show", "-p", "ActiveState", "--value", SERVICE).strip() == b"inactive"
    worker.finish_offline()
    run(CLI, "start")
    worker.check_result()
    check_worker_log(probe)
    probe.check_local_run(new_run)
    run(CLI, "uninstall")
    run(binary, "install")
    probe.request("session", expected=401)
    probe.request("logs", expected=401)
    probe.sign_in()
    logs.check_fresh()
    run_logs.check_fresh()
    probe.request(probe.lookup, expected=404)
    task = probe.request(probe.task)
    assert not any(plan["enabled"] for plan in task["plans"])
    assert task["last"] is None and not probe.request("tasks/runs")
    reboot.check(disarmed=True)
    backup.check_restored(disarmed=True)
    purge()
    ARTIFACT.unlink()
    check_session_restore(binary, probe, stopped, day)
    purge()
    print("Pug restore test passed")


def exercise(binary):
    require_empty_host()
    try:
        run_fixture(binary)
    finally:
        # Keep failed fixtures for diagnosis with scheduling stopped.
        if (UNITS / SERVICE).is_file():
            run("systemctl", "stop", SERVICE)


if __name__ == "__main__":
    if len(sys.argv) != 2:
        raise SystemExit("Usage: python3 scripts/restore_test.py /path/to/pug")
    exercise(Path(sys.argv[1]).resolve(strict=True))
