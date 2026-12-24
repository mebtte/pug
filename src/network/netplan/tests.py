"""Exercise the bundled code in temporary host trees, without touching real devices."""
import unittest
from unittest.mock import Mock

# macOS development hosts may only have the standard library. JSON fixtures are
# also valid YAML. Ubuntu additionally exercises the native YAML parser/generator.
if not yaml:
    parse_yaml = json.loads

    def edit_wifis(data, wifis, name):
        obj = json.loads(data)
        obj["network"]["wifis"] = wifis
        return encode(obj)


if not yaml or not shutil.which("netplan"):
    validate = Mock()


def simulate(*argv, **kwargs):
    if "--root-dir" in argv:
        run_command(*argv, **kwargs)
    else:
        assert argv[:2] == ("netplan", "generate")


run_command, command = command, simulate


class Profiles(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        (self.root / "run").mkdir()
        self.name = "wlan0"
        self.file = self.root / "etc/netplan/50-installer.yaml"
        self.request = dict(action="connect", ssid="guest", password="example-key",
                            security="wpa", hidden=True)

    def read(self):
        return Plan(self.name, self.root)

    def update(self, action, **input):
        plan = self.read()
        edit(plan, dict(action=action, **input))
        commit(plan, plan.changes(), lambda: None)
        return self.read()

    def test_restore_wifi_and_start_fresh(self):
        plan = self.update(**self.request)
        self.assertEqual(plan.saved(None), [dict(id=profile_id("guest"), ssid="guest",
                                                 autoConnect=True, active=False)])
        self.assertNotIn("example-key", str(plan.saved("guest")))
        self.assertEqual(plan.default.stat().st_mode & 0o777, 0o600)
        self.assertTrue(plan.profiles["guest"]["hidden"])
        self.assertFalse(plan.default.with_suffix(".manual").exists())
        plan = self.update("disconnect")
        self.assertEqual(plan.profiles["guest"]["password"], "example-key")
        plan = self.update("forget", id=profile_id("guest"))
        self.assertFalse(plan.saved(None))
        self.assertNotIn(b"example-key", b"".join(plan.original.values()))
        # A second host reflects only its own system profiles.
        target = self.root / "target"
        path = target / "etc/netplan/90-target.yaml"
        replace_file(path, definition("wlan2", {"access-points": {"target": {}}}))
        self.assertEqual(Plan("wlan2", target).saved("target")[0]["ssid"], "target")
        self.assertFalse(Plan(self.name, target).saved(None))

    def test_only_saved_networks_in_netplan_yaml_are_managed(self):
        static = {"addresses": ["192.0.2.5/24"], "access-points": {"on": {"password": "12345678"}}}
        original = definition(self.name, static)
        replace_file(self.file, original)
        # The active profile comes from Netplan even if an unrelated file is present.
        other = self.read().default.with_suffix(".manual")
        replace_file(other, b"unrelated")
        self.assertTrue(self.read().saved("on")[0]["autoConnect"])
        self.update("forget", id=profile_id("on"))
        self.assertFalse(self.read().saved(None))
        self.assertEqual(other.read_bytes(), b"unrelated")

    def test_forget_last_profile_resets_shared_settings_across_files(self):
        static = {"addresses": ["192.0.2.5/24"], "access-points": {"on": {"password": "12345678"}},
                  "nameservers": {"addresses": ["192.0.2.1"]}}
        replace_file(self.file, definition(self.name, static))
        extra = self.file.with_name("80-extra.yaml")
        replace_file(extra, definition(self.name, {"mtu": 1400, "access-points": {"001": {}}}))
        # While a network remains, its address, DNS and MTU are still in use.
        remaining = self.update("forget", id=profile_id("on"))
        self.assertEqual(remaining.profiles, {"001": {}})
        self.assertEqual(remaining.fragments[self.file.name]["addresses"], static["addresses"])
        self.assertEqual(remaining.fragments[self.file.name]["nameservers"], static["nameservers"])
        self.assertEqual(str(remaining.fragments[extra.name]["mtu"]), "1400")
        self.assertNotIn(b"12345678", b"".join(remaining.original.values()))

        edit(remaining, dict(action="forget", id=profile_id("001")))
        changes = remaining.changes()
        self.assertEqual(list(changes), [extra, self.file])
        commit(remaining, changes, lambda: None)
        cleared = self.read()
        self.assertFalse(cleared.saved(None) or cleared.fragments)
        self.assertFalse(cleared.default.with_suffix(".manual").exists())
        self.assertNotIn(b"192.0.2.", b"".join(cleared.original.values()))
        fresh = self.update(**self.request)
        self.assertEqual(list(fresh.fragments), [fresh.default.name])
        section = fresh.fragments[fresh.default.name]
        self.assertEqual(str(section["dhcp4"]).lower(), "true")
        self.assertTrue({"addresses", "nameservers", "mtu"}.isdisjoint(section))
        self.assertEqual(self.read().changes(), {})

    def test_forget_and_rejoin_in_the_default_file(self):
        default = self.read().default
        replace_file(default, definition(self.name, {"addresses": ["192.0.2.5/24"],
                                                     "access-points": {"guest": {}}}))
        for _ in range(2):
            plan = self.update("forget", id=profile_id("guest"))
            self.assertFalse(plan.fragments)
            self.assertFalse(plan.default.with_suffix(".manual").exists())
            self.assertEqual(set(plan.original), {default})
            plan = self.update(**self.request)
            section = plan.fragments[default.name]
            self.assertEqual(str(section["dhcp4"]).lower(), "true")
            self.assertNotIn("addresses", section)
            self.assertEqual(plan.profiles["guest"]["password"], "example-key")

    def test_failed_forget_restores_network_and_address(self):
        original = definition(self.name, {"addresses": ["192.0.2.5/24"],
                                          "access-points": {"home": {"password": "test-key"}}})
        replace_file(self.file, original)
        plan = self.read()
        edit(plan, dict(action="forget", id=profile_id("home")))
        with self.assertRaisesRegex(Failure, "service"):
            commit(plan, plan.changes(), lambda: require(False, "service"))
        self.assertEqual(self.read().original, {self.file: original})

    def test_rollback_and_external_edits(self):
        original = definition(self.name, {"dhcp4": True, "access-points": {"home": {}}})
        replace_file(self.file, original)
        plan = self.read()
        edit(plan, self.request)
        with self.assertRaisesRegex(Failure, "association"):
            commit(plan, plan.changes(), lambda: require(False, "association"))
        self.assertEqual(self.file.read_bytes(), original)
        self.file.write_bytes(original + b"\n")
        with self.assertRaisesRegex(Failure, "conflict"):
            commit(plan, plan.changes(), lambda: None)
        self.assertEqual(self.file.read_bytes(), original + b"\n")

    @unittest.skipUnless(yaml, "Ubuntu YAML parser")
    def test_static_and_ethernet_are_preserved(self):
        original = b"""# generated
network:
  version: 2
  wifis:
    wlan0:
      addresses: [192.0.2.5/24]
      access-points:
        '001': {password: '01234567'}
  ethernets:
    eth0:
      dhcp4: true
"""
        replace_file(self.file, original)
        plan = self.update(**self.request)
        self.assertEqual(plan.profiles["001"]["password"], "01234567")
        self.assertTrue(self.file.read_bytes().endswith(b"  ethernets:\n    eth0:\n      dhcp4: true\n"))
        self.assertFalse(self.update("forget", id=profile_id("guest")).changes())

    def test_scan_escapes_security_and_signal(self):
        result = scan_results("heading\n0\t2462\t-65\t[WPA2-PSK-CCMP][ESS]\tCafe\\x20A\n"
                              "1\t5180\t-30\t[SAE][ESS]\tOffice\n"
                              "2\t2462\t-85\t[ESS]\t\n")
        self.assertEqual([point["security"] for point in result], ["wpa", "sae"])
        self.assertEqual(result[0]["ssid"], "Cafe A")
        self.assertEqual(result[0]["signal"], 70)

    def test_forget_only_removes_target_from_running_supplicant(self):
        self.update(**self.request)
        plan = self.update("connect", ssid="other", security="open", hidden=False)
        runtime = Runtime.__new__(Runtime)
        runtime.had_config = True
        runtime.config = Mock()
        runtime.config.is_file.return_value = True
        runtime.wpa = Mock()
        runtime.wpa.network_id.return_value = "3"
        runtime.change(plan, dict(action="forget", id=profile_id("guest")), "other", [])
        runtime.wpa.network_id.assert_called_once_with("guest")
        runtime.wpa.ask.assert_called_once_with("REMOVE_NETWORK 3")
        runtime.wpa.reset_mock()
        runtime.change(self.read(), dict(action="disconnect"), "other", [])
        runtime.wpa.ask.assert_called_once_with("DISCONNECT")
        self.assertEqual(self.read().profiles, {"other": {}})

    def test_forget_preserves_other_adapters_and_respects_ownership(self):
        target = self.file.with_name("80-second.yaml")
        replace_file(target, definition("wlan1", {"access-points": {"office": {}}}))
        original = target.read_bytes()
        self.update(**self.request)
        self.assertFalse(self.update("forget", id=profile_id("guest")).saved(None))
        self.assertEqual(target.read_bytes(), original)
        self.assertEqual(Plan("wlan1", self.root).saved(None)[0]["ssid"], "office")
        with self.assertRaisesRegex(Failure, "device"):
            Plan("../other", self.root)
        replace_file(self.file, definition(self.name, {"renderer": "NetworkManager"}))
        with self.assertRaisesRegex(Failure, "owner"):
            self.read()

    def test_match_selectors_preserve_existing_ownership(self):
        mac = "aa:bb:cc:dd:ee:ff"
        replace_file(self.root / "sys/class/net/wlan0/address", mac.encode())
        for selector in ({"name": "wlan*"}, {"macaddress": mac.upper()}, {"driver": "*"}):
            replace_file(self.file, definition("existing", {"match": selector}))
            with self.assertRaisesRegex(Failure, "owner"):
                self.read()
        other = {"match": {"name": "wlan*", "macaddress": "00:11:22:33:44:55"}}
        replace_file(self.file, definition("other", other))
        self.assertFalse(self.read().fragments)


unittest.main()
