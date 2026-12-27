"""Writes krampus.json, the list of official modules.

    python3 .github/list.py <folder with the programs> <address they are published at>

The programs are called krampus-<name>-<system>, such as krampus-hash-linux-x86_64. Everything
in the list comes from the programs themselves, so it cannot differ from them.
"""

import hashlib
import json
import platform
import subprocess
import sys
from pathlib import Path

SYSTEMS = ["linux-x86_64", "macos-aarch64", "macos-x86_64"]


def here():
    system = {"Darwin": "macos", "Linux": "linux"}[platform.system()]
    processor = {"arm64": "aarch64"}.get(platform.machine(), platform.machine())
    return f"{system}-{processor}"


def main(folder, address):
    modules = []
    for own in sorted(Path(folder).resolve().glob(f"krampus-*-{here()}")):
        own.chmod(0o755)
        module = json.loads(subprocess.check_output([own, "--describe"]))
        module["binaries"] = {}
        for system in SYSTEMS:
            # A missing program is an error: nobody may lose a module by accident.
            program = own.with_name(f"krampus-{module['name']}-{system}")
            module["binaries"][system] = {
                "url": f"{address}/{program.name}",
                "sha256": hashlib.sha256(program.read_bytes()).hexdigest(),
            }
        modules.append(module)
    if not modules:
        sys.exit(f"There are no programs for {here()} in {folder}.")
    print(json.dumps({"modules": modules}, indent=2))


main(*sys.argv[1:])
