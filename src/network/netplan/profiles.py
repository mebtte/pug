"""Map one physical networkd device to its saved Wi-Fi profiles."""
from copy import deepcopy
from fnmatch import fnmatchcase


def encode(data):
    # JSON is a YAML subset. Use double-quoted strings even for numeric SSIDs.
    return (json.dumps(data, ensure_ascii=False, indent=2) + "\n").encode()


def definition(name, section):
    return encode({"network": {"version": 2, "wifis": {name: section}}})


def profile_id(ssid):
    return ssid.encode().hex()


def matches_adapter(root, name, section):
    # A logical ID can own the device under a different name. Match all
    # specified fields and defer to the owner when a selector is ambiguous.
    if section.get("set-name") == name:
        return True
    match = section.get("match")
    if match is None or not fnmatchcase(name, match.get("name", "*")):
        return False
    interface = root / "sys/class/net" / name
    if "macaddress" in match:
        paths = (interface / "address", interface / "perm_address")
        macs = {p.read_text().strip().lower() for p in paths if p.is_file()}
        if macs and match["macaddress"].lower() not in macs:
            return False
    if "driver" in match:
        driver = interface / "device/driver"
        patterns = match["driver"]
        if isinstance(patterns, str):
            patterns = [patterns]
        if driver.exists() and not any(fnmatchcase(driver.resolve().name, p) for p in patterns):
            return False
    return True


class Plan:
    def __init__(self, name, root=Path("/")):
        require(re.fullmatch(r"[a-zA-Z0-9_][a-zA-Z0-9_.-]{0,14}", name), "device")
        self.name = name
        self.root = root
        self.directory = root / "etc/netplan"
        self.default = self.directory / f"90-pug-{name}.yaml"
        self.original = sources(root)
        self.fragments = {}
        self.profiles = {}
        renderer = family = selected = None
        for path, data in self.original.items():
            net = parse_yaml(data).get("network", {})
            wifis = net.get("wifis", {})
            for kind in ("wifis", "ethernets"):
                for key, entry in net.get(kind, {}).items():
                    if key != "renderer":
                        require((kind == "wifis" or key != name) and
                                not matches_adapter(root, name, entry), "owner")
            renderer = net.get("renderer", renderer)
            family = wifis.get("renderer", family)
            if name not in wifis:
                continue
            section = wifis[name]
            # Vendor, transient and externally matched devices retain their owner.
            require(path.parent == self.directory and "match" not in section and
                    not path.is_symlink(), "owner")
            selected = section.get("renderer", selected)
            self.fragments[path.name] = section
            self.profiles.update(section.get("access-points", {}))
        require((selected or family or renderer or "networkd") == "networkd", "owner")

    def saved(self, current):
        return [dict(id=profile_id(ssid), ssid=ssid, autoConnect=True,
                     active=ssid == current) for ssid in self.profiles]

    def find(self, identifier):
        for ssid in self.profiles:
            if profile_id(ssid) == identifier:
                return ssid
        raise Failure("conflict")

    def forget(self, ssid):
        self.profiles.pop(ssid, None)
        for section in self.fragments.values():
            section.get("access-points", {}).pop(ssid, None)

    def add(self, ssid, config):
        if not self.fragments:
            # Forgetting the last network can leave an empty wifis mapping in
            # the host file. Reuse it without replacing unrelated settings.
            if self.default in self.original:
                net = parse_yaml(self.original[self.default]).get("network", {})
                require(net.get("wifis") == {}, "owner")
            self.fragments[self.default.name] = {
                "renderer": "networkd", "dhcp4": True, "optional": True,
            }
        self.profiles[ssid] = config
        first = next(iter(self.fragments.values()))
        first.setdefault("access-points", {})[ssid] = config

    def changes(self):
        result = {}
        # Netplan validates the first fragment before later YAML overrides.
        # Keep one enabled AP there if forgetting its last entry leaves only
        # profiles defined by later files.
        if self.profiles:
            first = next(iter(self.fragments.values())).setdefault("access-points", {})
            if not first:
                ssid = next(iter(self.profiles))
                for fragment in self.fragments.values():
                    fragment.get("access-points", {}).pop(ssid, None)
                first[ssid] = self.profiles[ssid]
        # Remove overrides before the first fragment containing the last AP.
        fragments = self.fragments.items()
        for filename, section in (fragments if self.profiles else reversed(fragments)):
            path = self.directory / filename
            data = self.original.get(path)
            if data is None:
                require(not any(p.name == filename for p in self.original), "owner")
                if self.profiles:
                    result[path] = definition(self.name, section)
                continue
            wifis = parse_yaml(data)["network"]["wifis"]
            previous = deepcopy(wifis)
            if self.profiles:
                wifis[self.name] = section
            else:
                wifis.pop(self.name, None)
            if wifis != previous:
                result[path] = edit_wifis(data, wifis, self.name)

        return result
