"""Apply one validated request to the selected Netplan device."""
import signal


def connection(request):
    config = {}
    if request["hidden"]:
        config["hidden"] = True
    if request["security"] == "wpa":
        config["password"] = request["password"]
    elif request["security"] == "sae":
        require(len(request["password"].encode()) >= 8, "password")
        config["auth"] = {"key-management": "sae", "password": request["password"]}
    else:
        require(request["security"] == "open")
    return config


def edit(plan, request):
    action = request["action"]
    if action in ("disconnect", "radio"):
        return None
    if action == "connect":
        ssid = request["ssid"]
        require(ssid not in plan.profiles, "conflict")
        plan.add(ssid, connection(request))
        return ssid

    ssid = plan.find(request["id"])
    if action == "activate":
        return ssid
    require(action == "forget")
    plan.forget(ssid)
    return None


class Runtime:
    def __init__(self, name):
        self.name = name
        self.wpa = Supplicant(name)
        self.unit = "netplan-wpa-" + name.replace("-", r"\x2d") + ".service"
        self.config = Path(f"/run/netplan/wpa-{name}.conf")
        self.had_config = self.config.is_file()
        if not self.had_config:
            # A running AP or another supplicant already controls this device.
            state = Path("/sys/class/net") / name / "operstate"
            require(not self.wpa.path.exists() and state.read_text().strip() != "up", "owner")

    def refresh(self, target, rewrite, recovery=False):
        if target is not None and not rewrite and not self.config.exists():
            command("netplan", "generate", reason="config")
        configured = self.config.is_file()
        require(configured or target is None)
        # Netplan generates a dedicated unit for each radio. Refresh networkd only
        # when the interface itself appears or disappears.
        if not configured and self.wpa.path.is_socket():
            command("systemctl", "stop", self.unit)
        if self.had_config != configured or (recovery and not self.wpa.path.is_socket()):
            command("systemctl", "daemon-reload")
            command("networkctl", "reload")
        if not configured:
            return
        if not self.wpa.path.is_socket():
            command("systemctl", "start", self.unit)
            wait_socket(self.wpa)
        elif rewrite:
            self.wpa.ask("RECONFIGURE")
        if target is not None:
            self.wpa.activate(target)

    def change(self, plan, request, current, switches):
        action = request["action"]
        removed = plan.find(request["id"]) if action == "forget" else None
        target = edit(plan, request)
        changes = plan.changes() if action in ("connect", "forget") else {}
        started = False

        def apply():
            nonlocal started
            started = True
            disconnect = action == "disconnect" or (removed is not None and removed == current)
            if disconnect and self.wpa.path.is_socket():
                self.wpa.ask("DISCONNECT")
            # Remove just the obsolete runtime network. RECONFIGURE could reconnect
            # a deliberately disconnected radio or interrupt another active network.
            if removed is not None and self.wpa.path.is_socket():
                identifier = self.wpa.network_id(removed)
                if identifier is not None:
                    self.wpa.ask("REMOVE_NETWORK " + identifier)
            if action == "radio":
                for path in switches:
                    (path / "soft").write_text("0" if request["enabled"] else "1")
            if (target is not None or self.had_config != self.config.is_file()
                    or (action == "radio" and request["enabled"])):
                self.refresh(target, bool(changes))

        try:
            commit(plan, changes, apply)
        except Exception:
            # Reload the previous on-disk settings only if a runtime action began.
            if started:
                try:
                    self.refresh(None, True, recovery=True)
                except Exception as error:
                    raise Failure("recovery") from error
            raise


def dispatch(name, request):
    require(yaml and shutil.which("netplan") and shutil.which("wpa_supplicant"), "packages")
    command("systemctl", "is-active", "--quiet", "systemd-networkd", reason="owner")
    plan = Plan(name)
    runtime = Runtime(name)
    switches, enabled, blocked = radio(name)
    action = request["action"]
    if action == "scan":
        require(enabled, "radio")
        return scan(name, runtime.wpa)
    current = runtime.wpa.current() if enabled else None
    ssid = current["ssid"] if current else None
    if action == "status":
        return dict(name=name, backend="netplan", enabled=enabled, blocked=blocked,
                    current=current, issue=None, saved=plan.saved(ssid))
    require(enabled or action in ("radio", "forget"), "radio")
    require(not blocked or action != "radio", "radio")
    require(action != "radio" or switches, "switch")
    runtime.change(plan, request, ssid, switches)


def handle_timeout(signum, frame):
    raise Failure("timeout")


def main():
    os.umask(0o077)
    signal.signal(signal.SIGALRM, handle_timeout)
    signal.alarm(55)  # Leave time to restore files if a running operation times out.
    try:
        result = dispatch(sys.argv[1], json.load(sys.stdin))
        print(json.dumps({"value": result}))
    except Failure as error:
        print(json.dumps({"error": str(error)}))
    except (TimeoutError, subprocess.TimeoutExpired):
        print('{"error":"timeout"}')
    except Exception:
        print('{"error":"service"}')
