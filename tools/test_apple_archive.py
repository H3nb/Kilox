# SPDX-License-Identifier: GPL-3.0-only
"""Reject platform confusion even when the Apple CPU slice is ARM64."""
import unittest

from test_sdk_hosts import validate_platform


class AppleArchive(unittest.TestCase):
    DEVICE = "MH_MAGIC_64 ARM64 ALL\n cmd LC_VERSION_MIN_IPHONEOS"
    SIM = "MH_MAGIC_64 ARM64 ALL\n platform iossimulator"

    def test_known_load_commands(self):
        validate_platform(self.DEVICE, False)
        validate_platform(self.DEVICE.replace("cmd LC_VERSION_MIN_IPHONEOS", "platform ios"), False)
        validate_platform(self.SIM, True)

    def test_swapped_and_mixed_platforms(self):
        for simulator in (True, False):
            opposite = self.DEVICE if simulator else self.SIM
            for data in [opposite, self.DEVICE + "\n" + self.SIM, "MH_MAGIC_64 ARM64 ALL"]:
                with self.assertRaises(RuntimeError):
                    validate_platform(data, simulator)

    def test_wrong_cpu(self):
        for data in [self.SIM.replace("ARM64", "X86_64"), self.SIM + "\nMH_MAGIC_64 X86_64 ALL"]:
            with self.assertRaises(RuntimeError):
                validate_platform(data, True)


if __name__ == "__main__":
    unittest.main()
