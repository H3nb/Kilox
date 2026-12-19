# SPDX-License-Identifier: GPL-3.0-only
"""Exercise the actual frontend adapters in their own test processes."""
import os
from pathlib import Path
import subprocess
import tempfile


def main():
    with tempfile.TemporaryDirectory() as directory:
        env = dict(os.environ, KILOX_EXCHANGE=directory)
        desktop = ["kilox-desktop", "desktop_snapshot_exchange", "--", "--ignored"]
        for args in (desktop, ["kilox-libretro", "snapshot_exchange"], desktop):
            result = subprocess.run(
                ["cargo", "test", "--locked", "-p", *args],
                cwd=Path(__file__).resolve().parents[1], env=env, stdout=subprocess.PIPE,
                text=True, check=False,
            )
            print(result.stdout[:1800])
            result.check_returncode()
            if "1 passed" not in result.stdout:
                raise RuntimeError("snapshot exchange test did not run")


if __name__ == "__main__":
    main()
