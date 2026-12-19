# SPDX-License-Identifier: GPL-3.0-only
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

import convert_unifont as font


class FontTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)

    def test_bad_glyph(self):
        data = (b'COPYRIGHT "SIL Open Font License version 1.1"\n'
                b'STARTCHAR A\nENCODING 65\nDWIDTH 7 0\nENDCHAR\n')
        with patch.object(font, "read_input", return_value=data):
            with self.assertRaisesRegex(ValueError, "Invalid width"):
                font.convert(check=True)

    def test_gzip(self):
        data = bytearray((font.FONT / font.BDF).read_bytes())
        for changed in (False, True):
            if changed:
                data[4] ^= 1
            (self.root / font.BDF).write_bytes(data)
            for flags in ([], ["-O"]):
                with self.subTest(flags=flags, changed=changed):
                    result = subprocess.run([
                        sys.executable, *flags, "-c",
                        "import convert_unifont as f,sys; f.FONT=f.Path(sys.argv[1]); "
                        "f.read_input(f.BDF,f.BDF_HASHES)", str(self.root)
                    ], cwd=Path(__file__).parent, capture_output=True, text=True)
                    if changed:
                        self.assertIn("ValueError: Compressed SHA-256 mismatch", result.stderr)
                        self.assertNotEqual(result.returncode, 0)
                    else:
                        self.assertEqual(result.returncode, 0, result.stderr)


if __name__ == "__main__":
    unittest.main()
