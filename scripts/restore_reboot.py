"""Exercise reboot tasks through the panel API on a disposable VM."""


class RebootProbe:
    def __init__(self, probe, day):
        self.request = probe.request
        self.day = day % 7
        # Keep the only enabled schedule several days beyond the drill.
        definition = {
            "name": "重启主机", "action": "reboot",
            "plans": [{"kind": "week", "cron": f"37 4 * * {self.day}", "enabled": True},
                      {"kind": "daily", "cron": "12 5 * * *", "enabled": False}],
        }
        info = self.request("tasks")
        assert all(task.get("action") != "reboot" for task in info["tasks"])
        saved = self.request("tasks", {"timezone": info["timezone"], "task": definition})
        self.expected = {saved["id"]: definition}
        self.deleted = None
        self.check()

    def presets(self):
        return [task for task in self.request("tasks")["tasks"] if task.get("action") == "reboot"]

    def check(self, *, disarmed=False):
        tasks = self.presets()
        assert sorted(row["id"] for row in tasks) == sorted(self.expected), tasks
        for row in tasks:
            task_id = row["id"]
            detail = self.request(f"tasks/{task_id}")
            assert detail == row, row
            assert {"code", "user", "interpreter", "timeout"}.isdisjoint(detail), detail
            expected = self.expected[task_id]
            if disarmed:
                expected = {**expected, "plans": [{**p, "enabled": False} for p in expected["plans"]]}
            assert all(detail[k] == v for k, v in expected.items()), detail
            assert len(detail["next"]) == (3 if any(p["enabled"] for p in expected["plans"]) else 0)
            assert detail["last"] is None
        if self.deleted is not None:
            self.request(f"tasks/{self.deleted}", expected=404)

    def edit(self):
        task, = self.presets()
        zone = task["timezone"]
        original = self.expected[task["id"]]
        updated = {**original, "name": "每周重启",
                   "plans": [{**original["plans"][0], "enabled": False},
                             {"kind": "week", "cron": f"19 5 * * {(self.day + 1) % 7}", "enabled": True}]}
        saved = self.request(f"tasks/{task['id']}", {"timezone": zone, "task": updated,
                             "revision": task["revision"]}, method="PUT")
        assert saved["revision"] != task["revision"]
        self.expected[task["id"]] = updated
        # Restore both an edited schedule and a newly created manual preset.
        manual = {"name": "手动重启", "action": "reboot", "plans": []}
        saved = self.request("tasks", {"timezone": zone, "task": manual})
        self.expected[saved["id"]] = manual
        temp = self.request("tasks", {"timezone": zone, "task": {**manual, "name": "临时重启"}})
        self.deleted = temp["id"]
        self.request(f"tasks/{self.deleted}/delete", {"revision": temp["revision"]}, expected=204)
        self.check()
