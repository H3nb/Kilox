# SPDX-License-Identifier: GPL-3.0-only
import json
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

import verify


class LicenseTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)

    def package(self, name, license_id, deps=""):
        directory = self.root / name
        (directory / "src").mkdir(parents=True, exist_ok=True)
        (directory / "src/lib.rs").write_text(f"// SPDX-License-Identifier: {license_id}\n")
        license_line = f'license="{license_id}"' if license_id else ""
        (directory / "Cargo.toml").write_text(
            f'[package]\nname="{name}"\nversion="1.0.0"\nedition="2021"\n{license_line}\n{deps}\n',
            encoding="utf-8")
        return directory

    def test_paths(self):
        for kind, via, license_id, reject in [
            ("dependencies", False, "GPL-3.0-only", True),
            ("dependencies", True, "GPL-3.0-only", True),
            ("build-dependencies", True, "GPL-3.0-only", True),
            ("dev-dependencies", False, "GPL-3.0-only", False),
            ("dependencies", False, None, True),
            ("dependencies", True, "MIT", False),
        ]:
            with self.subTest(kind=kind, via=via, license=license_id):
                self.package("leaf", license_id)
                optional = ",optional=true" if kind == "dependencies" and not via else ""
                deps = f'[{kind}]\nalias={{package="leaf",path="../leaf"{optional}}}'
                if via:
                    self.package("middle", "MIT", deps)
                    deps = '[dependencies]\nmiddle={path="../middle"}'
                sdk = self.package("sdk", "MPL-2.0", deps + "\n[workspace]")
                meta = json.loads(subprocess.check_output(
                    ["cargo", "metadata", "--offline", "--all-features", "--format-version", "1"],
                    cwd=sdk))
                with patch.object(verify, "ROOT", sdk):
                    errors = verify.project_license_errors(meta)
                self.assertEqual(any("leaf" in e for e in errors), reject, errors)
                if not reject:
                    self.assertEqual(errors, [])


if __name__ == "__main__":
    unittest.main()
