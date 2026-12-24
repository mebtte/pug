"""Check host-local traffic accounting against Linux and the live status stream."""

from contextlib import closing
from http.client import HTTPConnection
import json
from pathlib import Path
import sqlite3
import time


def checkpoint(database):
    # Wait for the background writer before opening the first status subscription.
    deadline = time.monotonic() + 45
    with closing(sqlite3.connect(database.as_uri() + "?mode=ro", uri=True)) as db:
        while time.monotonic() < deadline:
            row = db.execute("""
                SELECT since, at, counters, sum(rx), sum(tx)
                FROM traffic_baseline AS b CROSS JOIN traffic_daily AS d
                GROUP BY b.id HAVING max(d.day) = b.day
            """).fetchone()
            if row:
                return row
            time.sleep(0.2)
    raise AssertionError("Missing traffic checkpoint")


def live_network(probe):
    deadline = time.monotonic() + 45
    with closing(HTTPConnection("127.0.0.1", probe.port, timeout=45)) as connection:
        connection.request("GET", "/restore/api/status", headers={"Cookie": probe.cookie})
        with connection.getresponse() as response:
            assert response.status == 200, response.status
            while time.monotonic() < deadline:
                line = response.readline()
                assert line, "Status stream closed"
                if line.startswith(b"data:"):
                    network = json.loads(line[5:])["network"]
                    if network["periods"]:
                        return network
    raise AssertionError("Missing traffic periods")


class TrafficProbe:
    def __init__(self, database):
        # Bound the first sample by this host's installation, even on a slow VM.
        self.database = database
        self.installed = int(time.time())
        self.since = None
        self.rx = self.tx = 0

    def check(self, probe):
        since, at, raw, rx, tx = checkpoint(self.database)
        assert self.installed <= since <= at <= time.time(), (self.installed, since, at)
        assert self.since is None or since == self.since, (self.since, since)
        assert rx >= self.rx and tx >= self.tx
        if since == at:
            assert rx == tx == 0
        self.since, self.rx, self.tx = since, rx, tx

        counters = json.loads(raw)
        assert counters["boot"] == Path("/proc/sys/kernel/random/boot_id").read_text().strip()
        indexes = {(p / "ifindex").read_text().strip() for p in Path("/sys/class/net").iterdir()
                   if p.name not in ("lo", "lo0") and
                   any((p / marker).exists() for marker in ("phy80211", "wireless", "device"))}
        assert set(counters["cards"]) == indexes, (counters, indexes)

        live = live_network(probe)
        assert live["since"] == since, live
        assert [p["days"] for p in live["periods"]] == [1, 3, 7, 30, 90], live
        for key in ("rx", "tx"):
            totals = [p[key] for p in live["periods"]]
            assert totals == sorted(totals) and totals[-1] == live[key], live
        assert live["rx"] >= rx and live["tx"] >= tx, live
