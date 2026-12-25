# SPDX-License-Identifier: GPL-3.0-only
"""Fail closed before a checkout can contribute a mislabeled release."""
import unittest
from unittest.mock import patch

from sdk_contents import clean_revision
from qualify_sdk import validate_versions


class ReleaseChecks(unittest.TestCase):
    @patch("sdk_contents.subprocess.check_output")
    def test_changed_revision_and_dirty_source(self, git):
        git.side_effect = ["abc", "", "changed", "abc", " M crates/kilox-wasm/web/index.js"]
        self.assertEqual(clean_revision(), "abc")
        with self.assertRaisesRegex(ValueError, "unchanged"):
            clean_revision("abc")
        with self.assertRaisesRegex(ValueError, "clean"):
            clean_revision("abc")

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
