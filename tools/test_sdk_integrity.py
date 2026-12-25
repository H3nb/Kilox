# SPDX-License-Identifier: GPL-3.0-only
"""Negative acceptance cases for a generated SDK5A archive, never execute modified code."""
import io
import json
import unittest
import zipfile

from package_sdk import OUT, WINDOWS, run
from test_sdk_package import audit, digest


class PackageTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.revision = run("git", "rev-parse", "HEAD")
        root = OUT / cls.revision[:12]
        with zipfile.ZipFile(root / f"kilox-abi1-{WINDOWS}-default.zip") as archive:
            audit(archive, WINDOWS, "default", cls.revision)
            cls.files = {name: archive.read(name) for name in archive.namelist()}

    def reject(self, changes, message, rehash=True):
        files = self.files | changes
        if rehash:
            files["SHA256SUMS"] = "".join(
                f"{digest(data)}  {name}\n" for name, data in files.items()
                if name != "SHA256SUMS" and data is not None).encode()
        stream = io.BytesIO()
        with zipfile.ZipFile(stream, "w") as archive:
            for name, data in files.items():
                if data is not None:
                    archive.writestr(name, data)
        with zipfile.ZipFile(stream) as archive, self.assertRaisesRegex(ValueError, message):
            audit(archive, WINDOWS, "default", self.revision)

    def test_version_drift_after_rehash(self):
        info = json.loads(self.files["sdk.json"])
        info["sdk"] = "0.0.0-stale"
        self.reject({"sdk.json": json.dumps(info).encode()}, "Wrong SDK version")

    def test_corrupt_import_library(self):
        self.reject({"lib/kilox_cabi.dll.lib": b"broken"}, "Checksum mismatch", False)

    def test_header_drift_after_rehash(self):
        self.reject({"include/kilox.h": b"wrong version"}, "header differs")

    def test_missing_amr_attribution_after_rehash(self):
        name = next(n for n in self.files if n.startswith("notices/amr-nb-") and n.endswith("/NOTICE"))
        self.reject({name: None}, "Missing AMR")

    def test_mixed_feature_library_after_rehash(self):
        path = "lib/kilox_cabi.dll"
        with zipfile.ZipFile(OUT / self.revision[:12] / f"kilox-abi1-{WINDOWS}-minimal.zip") as lean:
            self.reject({path: lean.read(path)}, "AAC marker")


if __name__ == "__main__":
    unittest.main()
