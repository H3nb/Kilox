# SPDX-License-Identifier: GPL-3.0-only
"""Fail closed before a checkout can contribute a mislabeled release."""
import tempfile
from pathlib import Path
import unittest
import zipfile
from unittest.mock import patch

from sdk_contents import clean_revision
from qualify_sdk import rebuild, validate_versions


class ReleaseChecks(unittest.TestCase):
    @patch("sdk_contents.subprocess.check_output")
    def test_changed_revision_and_dirty_source(self, git):
        git.side_effect = ["abc", "", "changed", "abc", " M crates/kilox-wasm/web/index.js"]
        self.assertEqual(clean_revision(), "abc")
        with self.assertRaisesRegex(ValueError, "unchanged"):
            clean_revision("abc")
        with self.assertRaisesRegex(ValueError, "clean"):
            clean_revision("abc")

    def test_foreign_source_rejected_before_build(self):
        with tempfile.TemporaryDirectory() as tmp:
            folder = Path(tmp)
            source = folder / "src.zip"
            with zipfile.ZipFile(source, "w") as z:
                z.comment = b"old"
            archive = folder / "sdk.zip"
            with zipfile.ZipFile(archive, "w") as z:
                z.write(source, "sources/kilox.zip")
            with self.assertRaisesRegex(ValueError, "Source revision mismatch"):
                rebuild(archive, "current", True, folder)

    def test_version_mismatch(self):
        validate_versions()
        with patch("qualify_sdk.abi_version", return_value=0xffffeeee):
            with self.assertRaisesRegex(ValueError, "Stale ABI"):
                validate_versions()
        with patch("qualify_sdk.sdk_version", return_value="9.9.9-stale"):
            with self.assertRaisesRegex(ValueError, "Stale compatibility"):
                validate_versions()


if __name__ == "__main__":
    unittest.main()
