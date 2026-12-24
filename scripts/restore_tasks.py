"""Drive a task through the real HTTP API on the disposable restore VM."""

from http.client import HTTPConnection
import json
from pathlib import Path
import re
import subprocess
import time
from uuid import uuid4

ARTIFACT = Path("/var/lib/pug-task/restore-probe")


class TaskProbe:
    def __init__(self, port, credentials, day):
        self.port = port
        self.login = dict(line.split(": ", 1) for line in credentials.decode().splitlines()
                          if line.startswith(("Username: ", "Password: ")))
        # Generate the transcript in the worker. Its full value must never be
        # part of the script saved in the portable task definition.
        self.definition = {
            "name": "restore probe", "user": "pug-task", "interpreter": "sh", "timeout": 1,
            "code": ('set -eu\ntest "$HOME" -ef .\ntest ! -e restore-probe\n'
                     'echo result > restore-probe\nuuid=$(cat /proc/sys/kernel/random/uuid)\n'
                     'echo "pug-restore-$uuid"'),
            "plans": [{"kind": "week", "cron": f"38 4 * * {day % 7}", "enabled": True},
                      {"kind": "daily", "cron": "0 6 * * *", "enabled": False}],
        }
        self.sign_in()
        zone = self.request("tasks")["timezone"]
        saved = self.request("tasks", {"timezone": zone, "task": self.definition})
        self.task = f"tasks/{saved['id']}"

    def sign_in(self):
        self.cookie = ""
        self.request("login", {k.lower(): v for k, v in self.login.items()})

    def request(self, path, data=None, *, method=None, expected=200):
        connection = HTTPConnection("127.0.0.1", self.port, timeout=45)
        try:
            headers = {"X-Pug-Request": "1", "Content-Type": "application/json"}
            if self.cookie:
                headers["Cookie"] = self.cookie
            connection.request(method or ("GET" if data is None else "POST"), "/restore/api/" + path,
                               None if data is None else json.dumps(data), headers)
            response = connection.getresponse()
            body = response.read()
            assert response.status == expected, (path, response.status, body)
            if path == "login":
                self.cookie = response.getheader("Set-Cookie").split(";", 1)[0]
            return None if response.status == 204 else json.loads(body)
        finally:
            connection.close()

    def start_task(self, task):
        path = f"tasks/{task['id']}/run"
        key = uuid4().hex
        job = self.request(path, {"revision": task["revision"], "requestId": key})
        return job, f"{path}?requestId={key}"

    def run_task(self, task):
        job, lookup = self.start_task(task)
        deadline = time.monotonic() + 30
        while job["status"] == "running" and time.monotonic() < deadline:
            time.sleep(0.2)
            job = self.request(f"tasks/runs/{job['id']}")
        assert job["status"] == "success" and job["trigger"] == "manual", job
        return job, lookup

    def check_manual(self, task_id=None):
        # Create without a schedule, then exercise the same task after restore.
        if task_id is None:
            definition = {"name": "manual probe", "user": "pug-task", "interpreter": "sh",
                          "timeout": 1, "code": "echo manual"}
            saved = self.request("tasks", {"timezone": self.request("tasks")["timezone"],
                                           "task": definition})
            task_id = saved["id"]
        task = self.request(f"tasks/{task_id}")
        assert task["plans"] == [] and task["next"] == [] and task["last"] is None
        job, lookup = self.run_task(task)
        assert job["output"] == "manual\n" and job["exitCode"] == 0, job
        current = self.request(f"tasks/{task_id}")
        assert current["last"]["id"] == job["id"] and current["next"] == []
        assert self.request(lookup) == current["last"]
        return current, lookup

    def check_deleted(self, task, lookup):
        task_id = task["id"]
        self.request(f"tasks/{task_id}", expected=404)
        self.request(f"tasks/runs/{task['last']['id']}", expected=404)
        self.request(lookup, expected=404)
        assert not self.request(f"tasks/runs?taskId={task_id}")
        assert all(row["taskId"] != task_id for row in self.request("tasks/runs"))
        assert all(row["id"] != task_id for row in self.request("tasks")["tasks"])

    def execute(self):
        task = self.request(self.task)
        assert all(task[key] == value for key, value in self.definition.items())
        assert task["last"] is None and not self.request("tasks/runs")
        assert not ARTIFACT.exists()
        job, self.lookup = self.run_task(task)
        self.output = job["output"]
        assert re.fullmatch(r"pug-restore-[0-9a-f-]{36}\n", self.output), job
        assert self.output.strip() not in self.definition["code"]
        assert ARTIFACT.read_bytes() == b"result\n"
        return job["id"]

    def check_local_run(self, run_id):
        assert self.request("session")["username"] == self.login["Username"]
        # Looking up the original request must leave exactly one run on this host.
        run = self.request(self.lookup)
        assert run["id"] == run_id and run["status"] == "success" and run["exitCode"] == 0, run
        assert "output" not in run and run == self.request(self.task)["last"], run
        assert self.request(f"tasks/runs?taskId={run['taskId']}") == [run]
        assert self.request(f"tasks/runs/{run_id}")["output"] == self.output
        assert ARTIFACT.read_bytes() == b"result\n"


class RootProbe:
    def __init__(self, probe):
        self.probe = probe
        self.request = probe.request
        # Reuse the distant weekly schedule. Only inspect the script's identity
        # and working directory, leaving the privileged home directory untouched.
        self.definition = {**probe.definition, "name": "root probe", "user": "root",
                           "code": 'set -eu\ntest "$HOME" -ef .\nid -u\nid -g'}
        info = self.request("tasks")
        assert "root" not in info["users"]
        self.body = {"timezone": info["timezone"], "task": self.definition}
        self.request("tasks", self.body, expected=422)

    def save(self):
        saved = self.request("tasks", self.body)
        self.task = f"tasks/{saved['id']}"

    def execute(self):
        assert self.request("tasks")["users"] == ["root", "pug-task"]
        task = self.request(self.task)
        assert all(task[key] == value for key, value in self.definition.items())
        assert task["last"] is None
        job, _ = self.probe.run_task(task)
        assert job["user"] == "root" and job["output"] == "0\n0\n", job

    def check_revoked(self):
        assert "root" not in self.request("tasks")["users"]
        task = self.request(self.task)
        assert task["user"] == "root" and task["last"]["status"] == "success"
        self.request(self.task + "/run", {"revision": task["revision"]}, expected=422)
        assert self.request(self.task)["last"] == task["last"]


class WorkerProbe:
    # Gate each phase on the panel lifecycle, even on a slow VM. Appending to
    # one file exposes a replay even if it reuses the same run ID.
    code = """set -eu
echo before
echo before >> worker-steps
until test -e worker-resume; do sleep 0.2; done
echo middle >&2
echo middle >> worker-steps
until test -e worker-finish; do sleep 0.2; done
echo after
echo after >> worker-steps
exit 17
"""
    steps = ARTIFACT.with_name("worker-steps")
    resume = ARTIFACT.with_name("worker-resume")
    finish = ARTIFACT.with_name("worker-finish")

    def __init__(self, probe):
        self.request = probe.request
        definition = {**probe.definition, "name": "worker probe", "code": self.code,
                      "timeout": 3, "plans": []}
        saved = self.request("tasks", {"timezone": self.request("tasks")["timezone"],
                                       "task": definition})
        self.task = f"tasks/{saved['id']}"
        self.revision = {"revision": saved["revision"]}
        job, self.lookup = probe.start_task(saved)
        assert job["status"] == "running", job
        self.run_id = job["id"]
        self.detail = f"tasks/runs/{self.run_id}"
        self.units = [f"pug-task-{saved['id']}.service", f"pug-worker-{self.run_id}.service"]
        self.wait_for("before\n")
        self.pids = self.main_pids()
        self.check_running()

    def main_pids(self):
        raw = subprocess.check_output(["systemctl", "show", "-p", "MainPID", "--value",
                                       *self.units], timeout=10)
        pids = list(map(int, raw.split()))
        assert len(set(pids)) == len(self.units) and min(pids) > 0, (self.units, raw)
        return pids

    def wait_for(self, expected):
        deadline = time.monotonic() + 30
        while not self.steps.is_file() or self.steps.read_text() != expected:
            assert time.monotonic() < deadline, expected
            time.sleep(0.2)

    def check_running(self):
        task = self.request(self.task)
        assert task["revision"] == self.revision["revision"]
        last = task["last"]
        assert last["id"] == self.run_id and last["status"] == "running", last
        assert self.request(self.lookup) == last
        assert self.request(self.detail)["status"] == "running"

    def check_restart(self):
        self.check_running()
        self.request(self.task + "/run", self.revision, expected=409)
        self.request(self.task + "/delete", self.revision, expected=409)
        self.resume.touch(exist_ok=False)
        self.wait_for("before\nmiddle\n")
        self.check_running()

    def finish_offline(self):
        # Wait for both the script and its collector to exit before starting Pug.
        assert self.main_pids() == self.pids
        self.finish.touch(exist_ok=False)
        self.wait_for("before\nmiddle\nafter\n")
        deadline = time.monotonic() + 30
        while any(Path(f"/proc/{pid}").exists() for pid in self.pids):
            assert time.monotonic() < deadline, self.pids
            time.sleep(0.2)

    def check_result(self):
        job = self.request(self.detail)
        assert job["status"] == "failed" and job["exitCode"] == 17, job
        assert job["output"] == self.steps.read_text() == "before\nmiddle\nafter\n", job
        history = self.request(f"tasks/runs?taskId={job['taskId']}")
        assert [row["id"] for row in history] == [self.run_id], history
        assert self.request(self.lookup) == history[0]
        self.request(self.task + "/delete", self.revision, expected=204)
        self.request(self.detail, expected=404)
        self.request(self.lookup, expected=404)
        for path in [self.steps, self.resume, self.finish]:
            path.unlink()
