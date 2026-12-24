"""Mac development entry point for the Ubuntu VM and local preview."""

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


def check_vm():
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


def watch(with_web, preview=None):
    if preview is None:
        check_vm()
    web = server = None
    previous = {}
    try:
        while True:
            for child in (web, server):
                if child and child.poll() is not None:
                    return child.returncode

            # A local preview must claim 19528 before Vite exposes the API proxy.
            # An existing Ubuntu tunnel on the port will make the preview exit.
            if with_web and web is None and (preview is None or server is not None):
                web = subprocess.Popen(["node_modules/.bin/vite"], cwd="web", stdin=subprocess.PIPE)
            current = vm.sources()
            if current != previous:
                if preview is None and (not previous or previous.keys() - current.keys()):
                    directory = vm.workspace()
                previous = current
                try:
                    if preview is not None:
                        subprocess.run(["cargo", "build", "--locked", "--target-dir", "target"], check=True)
                        command = ["target/debug/pug", "preview", *preview]
                    else:
                        vm.compile_remote(directory, current, "debug")
                        # The VM's PTY ties the foreground server to this SSH connection.
                        command = vm.ssh(
                            f"exec sudo ./{vm.TARGET}/debug/pug serve", "-tt", "-L", vm.FORWARD,
                        )
                except subprocess.CalledProcessError:
                    if preview is not None and server is None:
                        raise
                    print("Build failed. Waiting for source changes.", flush=True)
                else:
                    # Keep serving the last good build until a replacement is ready.
                    stop(server)
                    server = subprocess.Popen(command)
            time.sleep(0.5)
    finally:
        stop(server)
        stop(web)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("task", choices=["dev", "dev-local", "dev-wifi", "dev-server", "test-linux", "build", "deploy"])
    task = parser.parse_args().task
    if task in ("dev-local", "dev-wifi"):
        return watch(True, preview=["--wifi"] if task == "dev-wifi" else [])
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
    signal.signal(signal.SIGHUP, lambda *_: sys.exit(129))
    try:
        raise SystemExit(main())
    except KeyboardInterrupt:
        raise SystemExit(130)
    except subprocess.CalledProcessError as error:
        raise SystemExit(error.returncode)
