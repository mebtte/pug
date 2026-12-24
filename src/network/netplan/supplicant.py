"""Wireless runtime state and actions on one networkd interface."""
import codecs
from contextlib import contextmanager
import socket


def unescape_ssid(value):
    try:
        return codecs.escape_decode(value.encode())[0].decode()
    except (ValueError, UnicodeError):
        return None


def security(flags):
    if "PSK" in flags or "WPA2-Personal" in flags:
        return "wpa"
    if "SAE" in flags:
        return "sae"
    if flags == "NONE" or re.fullmatch(r"(\[(ESS|WPS|WPS-PBC|WPS-PIN)\])+", flags):
        return "open"
    return "unsupported"


def number(value):
    try:
        return int(value)
    except (TypeError, ValueError):
        return None


def access_point(ssid, flags, freq, level, rate=None):
    dbm = number(level)
    strength = max(0, min(100, 2 * (dbm + 100))) if dbm is not None else None
    return dict(ssid=ssid, security=security(flags), signal=strength,
                frequency=max(0, number(freq) or 0) or None, rate=max(0, number(rate) or 0) or None)


def scan_results(reply):
    result = []
    for row in reply.splitlines()[1:]:
        parts = row.split("\t", 4)
        if len(parts) == 5:
            _, freq, level, flags, raw = parts
            ssid = unescape_ssid(raw)
            if ssid and ssid.isprintable():
                result.append(access_point(ssid, flags, freq, level))
    return result


class Supplicant:
    def __init__(self, name, directory=Path("/run/wpa_supplicant")):
        self.path = directory / name

    @contextmanager
    def socket(self):
        # Linux autobinds an abstract address, so no writable public socket path is needed.
        with socket.socket(socket.AF_UNIX, socket.SOCK_DGRAM) as sock:
            sock.settimeout(2)
            sock.bind("")
            sock.connect(str(self.path))
            yield sock

    def ask(self, query, check=True):
        with self.socket() as sock:
            sock.send(query.encode())
            reply = sock.recv(65536).decode(errors="replace").rstrip("\n")
        if check:
            require(reply == "OK", "service")
        return reply

    def fields(self, query):
        result = self.ask(query, False).splitlines()
        return dict(line.split("=", 1) for line in result if "=" in line)

    def current(self):
        if not self.path.is_socket():
            return None
        status = self.fields("STATUS")
        if status.get("wpa_state") != "COMPLETED":
            return None
        ssid = unescape_ssid(status.get("ssid", ""))
        if ssid:
            poll = self.fields("SIGNAL_POLL")
            return access_point(ssid, status.get("key_mgmt", ""), status.get("freq"),
                                poll.get("RSSI"), poll.get("LINKSPEED"))

    def scan(self):
        with self.socket() as events:
            events.send(b"ATTACH")
            require(events.recv(128).strip() == b"OK", "scan")
            try:
                require(self.ask("SCAN", False) in ("OK", "FAIL-BUSY"), "scan")
                end = time.monotonic() + 12
                while time.monotonic() < end:
                    events.settimeout(max(0.1, end - time.monotonic()))
                    if b"CTRL-EVENT-SCAN-RESULTS" in events.recv(4096):
                        return scan_results(self.ask("SCAN_RESULTS", False))
            finally:
                events.send(b"DETACH")
        raise Failure("scan")

    def network_id(self, ssid):
        for line in self.ask("LIST_NETWORKS", False).splitlines()[1:]:
            fields = line.split("\t")
            if len(fields) > 1 and fields[0].isdigit() and unescape_ssid(fields[1]) == ssid:
                return fields[0]
        return None

    def activate(self, ssid):
        identifier = self.network_id(ssid)
        require(identifier is not None, "config")
        self.ask("SELECT_NETWORK " + identifier)
        self.ask("RECONNECT")
        end = time.monotonic() + 20
        while time.monotonic() < end:
            status = self.fields("STATUS")
            if (status.get("wpa_state") == "COMPLETED" and
                    unescape_ssid(status.get("ssid", "")) == ssid):
                # SELECT_NETWORK disabled the other profiles. Restore their fallback role.
                self.ask("ENABLE_NETWORK all")
                return
            time.sleep(0.5)
        raise Failure("association")


def wait_socket(supplicant):
    for _ in range(40):
        if supplicant.path.is_socket():
            return
        time.sleep(0.1)
    raise Failure("service")


def scan(name, supplicant):
    if supplicant.path.is_socket():
        return supplicant.scan()
    # A fresh server may have a radio but no network yet. Scan with a transient
    # foreground supplicant that has no credentials and no persistent config.
    with tempfile.TemporaryDirectory(dir="/run") as folder:
        child = subprocess.Popen(["wpa_supplicant", "-i", name, "-C", folder],
                                 stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
                                 stderr=subprocess.DEVNULL)
        try:
            temporary = Supplicant(name, Path(folder))
            wait_socket(temporary)
            return temporary.scan()
        finally:
            child.terminate()
            try:
                child.wait(2)
            except subprocess.TimeoutExpired:
                child.kill()
                child.wait()


def radio(name):
    phy = Path("/sys/class/net") / name / "phy80211"
    switches = list(phy.glob("rfkill*"))
    blocked = any((path / "hard").read_text().strip() == "1" for path in switches)
    disabled = any((path / "soft").read_text().strip() == "1" for path in switches)
    return switches, not (blocked or disabled), blocked
