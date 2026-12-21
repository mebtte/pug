import subprocess
import unittest
from pathlib import Path
from unittest.mock import Mock, patch

import dev
import dev_vm as vm


class DevelopmentTests(unittest.TestCase):
    def test_debug_inputs_include_embedded_files_and_exclude_local_state(self):
        files = vm.sources()
        for path in (
            "Cargo.lock", "src/main.rs", "src/cli/install/pug.service",
            "config.example.toml", "migrations/0001_accounts.sql",
        ):
            self.assertIn(Path(path), files)
        self.assertFalse(any(path.parts[0] in ("build", "web", ".dev", ".git") for path in files))

    @patch("dev_vm.remote")
    def test_only_generated_workspaces_are_accepted(self, remote):
        remote.return_value = ".cache/pug-dev/src.X12345AB"
        self.assertEqual(vm.workspace(), remote.return_value)
        for path in ("/opt/pug", "../", "src.X12345AB; echo hello"):
            remote.return_value = path
            with self.assertRaises(SystemExit):
                vm.workspace()

    @patch("dev_vm.subprocess.run")
    def test_development_build_uses_no_privileged_command(self, run):
        vm.compile_remote(".cache/pug-dev/src.X12345AB", [Path("src/main.rs")], "debug")
        sync, compile_step = run.call_args_list
        self.assertEqual(sync.kwargs["input"], b"src/main.rs")
        command = compile_step.args[0][-1]
        self.assertIn("cargo build --locked", command)
        self.assertIn("unset GITHUB_ACTIONS PUG_VERSION PUG_UPDATE_PUBLIC_KEY", command)
        self.assertNotIn("sudo", command)

    @patch("dev_vm.subprocess.run", side_effect=subprocess.CalledProcessError(1, "rsync"))
    def test_sync_failure_stops_build(self, run):
        with self.assertRaises(subprocess.CalledProcessError):
            vm.compile_remote(".cache/pug-dev/src.X12345AB", [Path("src/main.rs")], "release")
        run.assert_called_once()

    def test_reload_replaces_server_only_after_successful_build(self):
        first = Mock()
        first.poll.return_value = None
        second = Mock()
        second.poll.return_value = None
        builds = [{"old": 1}, {"old": 2}, {"new": 3}]

        def compile_step(directory, files, task):
            first.terminate.assert_not_called()
            if files == builds[1]:
                raise subprocess.CalledProcessError(1, "cargo")

        with patch("dev.subprocess.run"), patch("dev.time.sleep", side_effect=[None, None, KeyboardInterrupt]), \
             patch("dev_vm.workspace", return_value="src.X12345AB") as workspace, \
             patch("dev_vm.sources", side_effect=builds), \
             patch("dev_vm.compile_remote", side_effect=compile_step), \
             patch("dev.subprocess.Popen", side_effect=[first, second]) as start, \
             patch("builtins.print"), self.assertRaises(KeyboardInterrupt):
            dev.watch(False)
        self.assertEqual(workspace.call_count, 2)
        self.assertEqual(start.call_count, 2)
        self.assertIn("127.0.0.1:19528:127.0.0.1:9527", start.call_args.args[0])
        first.terminate.assert_called_once()
        second.terminate.assert_called_once()


if __name__ == "__main__":
    unittest.main()
