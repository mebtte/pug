"""Sign the two Linux assets after all architecture builds have succeeded."""
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess


def openssl(key, *args):
    # Feed the PEM through stdin so the private key stays out of files and arguments.
    return subprocess.run(
        ["openssl", *args], input=key, stdout=subprocess.PIPE, check=True,
        env={"PATH": os.environ["PATH"]},
    ).stdout


def sign():
    version = os.environ["PUG_VERSION"]
    if not re.fullmatch(r"(0|[1-9][0-9]*)(\.(0|[1-9][0-9]*)){2}", version):
        raise SystemExit("Expected an x.y.z tag")

    key = os.environ["PUG_UPDATE_PRIVATE_KEY"].encode()
    public = openssl(key, "pkey", "-pubout", "-outform", "DER")
    # RFC 8410 SubjectPublicKeyInfo header for a raw 32-byte Ed25519 key.
    expected = bytes.fromhex("302a300506032b6570032100" + os.environ["PUG_UPDATE_PUBLIC_KEY"])
    if len(expected) != 44 or public != expected:
        raise SystemExit("The signing key must match the embedded Ed25519 key")

    files = {}
    for arch in ("amd64", "arm64"):
        path = Path(f"pug-linux-{arch}")
        size = path.stat().st_size
        if path.is_symlink() or not path.is_file() or not 0 < size <= 256 * 1024 * 1024:
            raise SystemExit(f"Invalid asset {path}")
        digest = hashlib.sha256()
        with path.open("rb") as asset:
            for block in iter(lambda: asset.read(1024 * 1024), b""):
                digest.update(block)
        files[path.name] = {"size": size, "sha256": digest.hexdigest()}

    manifest = Path("manifest.json")
    manifest.write_text(json.dumps({"version": version, "files": files}, indent=2) + "\n")
    signature = openssl(
        key, "pkeyutl", "-sign", "-rawin", "-inkey", "/dev/stdin", "-in", str(manifest)
    )
    Path("manifest.json.sig").write_bytes(signature)


if __name__ == "__main__":
    sign()
