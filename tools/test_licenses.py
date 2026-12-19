# SPDX-License-Identifier: GPL-3.0-only
import json
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

import generate_libretro_overlay as overlay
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

    def test_player_boundary(self):
        for kind in (None, "build", "dev"):
            with self.subTest(kind=kind), patch.object(verify, "ROOT", self.root):
                meta = {
                    "workspace_members": ["sdk", "player"],
                    "packages": [
                        {"id": "sdk", "name": "sdk", "license": "MPL-2.0"},
                        {"id": "player", "name": "kilox-desktop", "license": "GPL-3.0-only"},
                        {"id": "bridge", "name": "bridge", "source": None, "license": "MIT"},
                    ],
                    "resolve": {"nodes": [
                        {"id": "sdk", "deps": [{"pkg": "bridge", "dep_kinds": [{"kind": None}]}]},
                        {"id": "bridge", "deps": [{"pkg": "player", "dep_kinds": [{"kind": kind}]}]},
                        {"id": "player", "deps": []},
                    ]},
                }
                errors = verify.project_license_errors(meta)
                self.assertEqual(errors, [] if kind == "dev" else ["SDK depends on GPL Player code"])

    def test_generated_presets(self):
        with patch.object(overlay, "OUT_DIR", self.root):
            overlay.generate_images()
            overlay.generate_cfg()
        presets = list(self.root.glob("*.cfg"))
        self.assertTrue(presets)
        for path in presets:
            self.assertEqual(path.read_text(encoding="utf-8").splitlines()[0],
                             "# SPDX-License-Identifier: MPL-2.0", path)

    def test_component_headers(self):
        mpl, gpl = "MPL-2.0", "GPL-3.0-only"
        files = {
            "crates/kilox-libretro/tests/example.rs": mpl,
            "crates/kilox-desktop/tests/example.rs": gpl,
            "crates/kilox-libretro/build.rs": mpl,
            "crates/kilox-libretro/overlays/sample/layout.cfg": mpl,
            "crates/kilox-libretro/kilox_libretro.info": mpl,
            "tools/generate_libretro_overlay.py": gpl,
            "crates/kilox-libretro/tests/release_smoke.py": mpl,
            "crates/kilox-ffi/examples/bench_baseline.rs": gpl,
            "android/app/src/main/java/org/kilox/android/NativeEngine.kt": mpl,
            "examples/demo.rs": "MIT",
        }
        meta = {"workspace_members": [], "packages": [], "resolve": {"nodes": []}}
        with patch.object(verify, "ROOT", self.root):
            for name, expected in files.items():
                with self.subTest(name=name):
                    path = self.root / name
                    path.parent.mkdir(parents=True, exist_ok=True)
                    prefix = "//" if path.suffix in (".rs", ".kt") else "#"
                    for license_id in (gpl if expected == mpl else mpl, expected):
                        body = f'{prefix} SPDX-License-Identifier: {license_id}\n'
                        if path.suffix == ".info":
                            body += f'license = "{license_id}"\n'
                        path.write_text(body, encoding="utf-8")
                        errors = verify.project_license_errors(meta)
                        self.assertEqual(bool(errors), license_id != expected, errors)

    def test_paths(self):
        for kind, via, license_id, reject in [
            ("dependencies", False, "GPL-3.0-only", True),
            ("dependencies", True, "GPL-3.0-only", True),
            ("build-dependencies", True, "GPL-3.0-only", True),
            ("dev-dependencies", False, "GPL-3.0-only", False),
            ("dependencies", False, None, True),
            ("dependencies", True, "MIT", False),
            ("dependencies", False, "MPL-2.0", True),
            ("dependencies", False, "LicenseRef-Private", True),
            ("build-dependencies", False, "Apache-2.0", False),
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
