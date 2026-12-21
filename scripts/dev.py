"""Mac development entry point. The Ubuntu VM owns the backend and its state."""

import argparse
import re
import signal
import subprocess
import sys
import time

import dev_vm as vm


def stop(process):
    if process is not None and process.poll() is None:
        process.terminate()
        try:
            process.wait(timeout=5)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait()


def watch(with_web):
    subprocess.run(vm.ssh("""
        if [ ! -d /opt/pug ]; then
            echo 'Install Pug on this VM first with make deploy.' >&2
            exit 1
        fi
        if systemctl is-active --quiet pug.service; then
            echo 'Run sudo pug stop in the VM before starting the development backend.' >&2
            exit 1
        fi
    """, "-n"), check=True)
    web = server = None
    previous = {}
    try:
        if with_web:
            web = subprocess.Popen(["node_modules/.bin/vite"], cwd="web", stdin=subprocess.PIPE)
        while True:
            for child in (web, server):
                if child and child.poll() is not None:
                    return child.returncode

            current = vm.sources()
            if current != previous:
                if not previous or previous.keys() - current.keys():
                    directory = vm.workspace()
                previous = current
                try:
                    vm.compile_remote(directory, current, "debug")
                except subprocess.CalledProcessError:
                    print("Build failed. Waiting for source changes.", flush=True)
                else:
                    # The VM's PTY ties the foreground server to this SSH connection.
                    # Keep serving the last good build until a replacement is ready.
                    stop(server)
                    server = subprocess.Popen(vm.ssh(
                        f"exec sudo ./{vm.TARGET}/debug/pug serve", "-tt", "-L", vm.FORWARD,
                    ))
            time.sleep(0.5)
    finally:
        stop(server)
        stop(web)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("task", choices=["dev", "dev-server", "test-linux", "build", "deploy"])
    task = parser.parse_args().task
    if not re.fullmatch(r"[a-zA-Z0-9_][a-zA-Z0-9_@.-]*", vm.VM):
        parser.error("Set VM to an SSH hostname, alias or user@host")
    if task in ("dev", "dev-server"):
        return watch(task == "dev")
    if task == "test-linux":
        vm.compile_remote(vm.workspace(), vm.sources(), task)
    else:
        vm.build_release(task == "deploy")


if __name__ == "__main__":
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(143))
    try:
        raise SystemExit(main())
    except KeyboardInterrupt:
        raise SystemExit(130)
    except subprocess.CalledProcessError as error:
        raise SystemExit(error.returncode)
