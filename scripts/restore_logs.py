"""Check host-local audit retention through the installed panel."""

from contextlib import closing
import sqlite3
import time
from urllib.parse import urlencode
from uuid import uuid4


def check_command(probe, category, action, result="success", count=1):
    params = urlencode({"category": category, "result": result, "q": action})
    rows = probe.request(f"logs?{params}")["records"]
    commands = [r for r in rows if r["action"] == action and r["actor"] == "命令行"]
    assert len(commands) == count and all(r["ip"] is None for r in commands), (action, rows)


def login_record(probe):
    records = probe.request("logs?category=auth&result=success")["records"]
    login, = [row for row in records if row["action"] == "登录"]
    assert login["actor"] == probe.login["Username"] and login["ip"] == "127.0.0.1"
    return login


class LogProbe:
    def __init__(self, probe, database):
        self.probe = probe
        self.database = database
        self.login = login_record(probe)
        self.marker = uuid4().hex
        self.query = f"logs?q={self.marker}"
        # Simulate old events without changing the host clock or task schedules.
        now = int(time.time())
        self.kept = now - 89 * 86400
        with closing(sqlite3.connect(database.as_uri() + "?mode=rw", uri=True)) as db:
            db.executemany("""
                INSERT INTO audit_log(time, category, result, action, detail, actor)
                VALUES (?, 'system', 'info', '恢复演练', ?, '系统')
            """, [(at, self.marker) for at in (self.kept, now - 91 * 86400)])
            db.commit()
        page = probe.request(self.query)
        assert page["total"] == 1 and page["records"][0]["time"] == self.kept
        assert probe.request(self.query + "&days=30")["total"] == 0

    def check_retained(self):
        assert login_record(self.probe) == self.login
        assert self.probe.request(self.query)["total"] == 1
        # Verify physical cleanup as well as the API's sliding time window.
        with closing(sqlite3.connect(self.database.as_uri() + "?mode=ro", uri=True)) as db:
            rows = db.execute("SELECT time FROM audit_log WHERE detail=?", (self.marker,))
            assert rows.fetchall() == [(self.kept,)]

    def check_fresh(self):
        # Startup and the new login already have their own entries.
        login_record(self.probe)
        assert self.probe.request(self.query)["total"] == 0


def check_worker_log(probe):
    # The worker published its result while the panel was stopped. The audit
    # event survives deletion of the corresponding task and its transcript.
    page = probe.request("logs?category=tasks&result=failure&q=worker%20probe")
    event, = [row for row in page["records"] if row["action"] == "执行脚本"]
    assert "退出码 17" in event["detail"]
