"""Check CLI and panel backups on the disposable restore VM."""

from contextlib import closing
import json
from pathlib import Path
import sqlite3
import subprocess
import tarfile
from tempfile import TemporaryDirectory

DATABASE = "file:/opt/pug/data/pug.db?mode=ro"


def task_key(db, task_id):
    key, = db.execute("SELECT task_key FROM task WHERE id=?", (task_id,)).fetchone()
    return key


def check_snapshot(path, task_id, definition):
    info = path.stat()
    assert info.st_uid == 0 and info.st_mode & 0o777 == 0o600, info
    with tarfile.open(path, "r:gz") as archive:
        files = [entry.name for entry in archive if entry.isfile()]
        assert sorted(files) == ["pug/config.toml", "pug/data/pug.db"], files
        assert all(entry.isfile() or (entry.isdir() and entry.name in ("pug", "pug/data"))
                   for entry in archive)
        config = archive.extractfile("pug/config.toml").read()
        assert config == Path("/opt/pug/config.toml").read_bytes()
        # The most recent edit may be in the live WAL. The snapshot must contain
        # it even when opened by itself, without any SQLite sidecar files.
        with TemporaryDirectory() as folder:
            database = Path(folder) / "pug.db"
            database.write_bytes(archive.extractfile("pug/data/pug.db").read())
            with closing(sqlite3.connect(database.as_uri() + "?immutable=1", uri=True)) as db:
                assert db.execute("PRAGMA quick_check").fetchall() == [("ok",)]
                row = db.execute("SELECT definition FROM task WHERE id=?", (task_id,)).fetchone()
                assert row and json.loads(row[0]) == definition, row


def check_cli(cli, directory, task_id, definition):
    default = Path(subprocess.check_output([cli, "backup"], cwd=directory, text=True).strip())
    named = Path(subprocess.check_output([cli, "backup", directory], text=True).strip())
    assert default != named
    for generated in (default, named):
        assert generated.parent == directory and generated.match("pug-*.tar.gz"), generated
        check_snapshot(generated, task_id, definition)
    explicit = directory / "custom.tar.gz"
    assert subprocess.check_output([cli, "backup", explicit], text=True).strip() == str(explicit)
    check_snapshot(explicit, task_id, definition)
    original = explicit.read_bytes()
    for path in (explicit, "/opt/pug", "/opt/pug/data", "/opt/pug/bin",
                 "/opt/pug/local", "/opt/pug/cache", "/opt/pug/backup"):
        attempt = subprocess.run([cli, "backup", path], capture_output=True)
        assert attempt.returncode > 0, attempt
    assert explicit.read_bytes() == original


def stopped_backup(cli, task_id, definition):
    # The same two-file archive is the migration source with or without a live panel.
    with TemporaryDirectory() as folder:
        path = Path(subprocess.check_output([cli, "backup", folder], text=True).strip())
        check_snapshot(path, task_id, definition)
        return path.read_bytes()


def run_backup(probe, task, definition, path):
    job, lookup = probe.run_task(task)
    files = list(path.parent.iterdir())
    assert files == [path] and str(path) in job["output"], (files, job)
    check_snapshot(path, task["id"], definition)
    return path.read_bytes(), lookup


class BackupProbe:
    def __init__(self, probe, cli, service):
        self.request = probe.request
        pid_command = ["systemctl", "show", "-p", "MainPID", "--value", service]
        pid = int(subprocess.check_output(pid_command))
        assert pid > 0
        base = Path("/var/backups")
        base.mkdir(mode=0o700, exist_ok=True)
        with TemporaryDirectory(dir=base) as folder:
            chosen = Path(folder) / "nightly backup"
            chosen.mkdir()
            picker = "tasks/backup-directories"
            listing = self.request(picker, {"path": folder})
            assert listing == {"path": folder, "directories": [chosen.name],
                               "selectable": True, "truncated": False}, listing
            self.request(picker, {"path": "/opt/pug"}, expected=422)
            zone = self.request("tasks")["timezone"]
            invalid = {"name": "invalid", "action": "backup", "directory": folder,
                       "filename": "../x.tar.gz"}
            self.request("tasks", {"timezone": zone, "task": invalid}, expected=422)
            self.expected = {}
            self.exercise(probe, cli, zone, chosen)
            custom = Path(folder) / "custom"
            custom.mkdir()
            # Restore from the last replacement. It must include both presets.
            self.archive = self.exercise(probe, cli, zone, custom, "nightly pug")
        assert int(subprocess.check_output(pid_command)) == pid
        assert self.request("session")["username"] == probe.login["Username"]
        print("Pug online backup checks passed")

    def exercise(self, probe, cli, zone, chosen, filename=""):
        initial = {"name": f"{chosen.name} probe", "action": "backup",
                   "directory": str(chosen.parent)}
        saved = self.request("tasks", {"timezone": zone, "task": initial})
        task_id = saved["id"]
        definition = {**initial, "directory": str(chosen), "plans": probe.definition["plans"]}
        if filename:
            definition["filename"] = filename
        # Pin the old view so both snapshots have to include edits in the WAL.
        with closing(sqlite3.connect(DATABASE, uri=True)) as reader:
            reader.execute("BEGIN")
            key = task_key(reader, task_id)
            edit = {"timezone": zone, "revision": saved["revision"], "task": definition}
            task = self.request(f"tasks/{task_id}", edit, method="PUT")
            if filename:
                definition["filename"] = filename + ".tar.gz"
                assert task["filename"] == definition["filename"], task
            else:
                check_cli(cli, chosen.parent, task_id, definition)
            path = chosen / definition.get("filename", f"pug-task-{key}.tar.gz")
            first, _ = run_backup(probe, task, definition, path)
            renamed = {**definition, "name": f"{chosen.name} renamed"}
            edit = {"timezone": zone, "revision": task["revision"], "task": renamed}
            edited = self.request(f"tasks/{task_id}", edit, method="PUT")
            attempt = subprocess.run([cli, "backup", path], capture_output=True)
            assert attempt.returncode > 0 and path.read_bytes() == first, attempt
            # An open reader keeps the first complete archive while the
            # same pathname publishes the renamed task for restoration.
            with path.open("rb") as previous:
                archive, lookup = run_backup(probe, edited, renamed, path)
                assert previous.read() == first and archive != first
        self.expected[task_id] = (key, renamed, lookup)
        return archive

    def check_restored(self, *, disarmed=False):
        # A new host can have different mounts. Keep the destination in
        # the definition even before the backup disk becomes available.
        with closing(sqlite3.connect(DATABASE, uri=True)) as db:
            for task_id, (key, expected, lookup) in self.expected.items():
                task = self.request(f"tasks/{task_id}")
                assert task_key(db, task_id) == key
                if disarmed:
                    plans = [{**p, "enabled": False} for p in expected["plans"]]
                    expected = {**expected, "plans": plans}
                assert all(task[k] == value for k, value in expected.items()), task
                assert not Path(task["directory"]).exists()
                assert task["last"] is None and not self.request(f"tasks/runs?taskId={task_id}")
                self.request(lookup, expected=404)
