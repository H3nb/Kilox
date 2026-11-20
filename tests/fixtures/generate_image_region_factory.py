# SPDX-License-Identifier: GPL-3.0-only
"""Package the original image-region factory probe without API declarations."""
from pathlib import Path
from sys import argv
from zipfile import ZIP_STORED, ZipFile, ZipInfo

classes = Path(argv[1])
root = Path(__file__).resolve().parent
with ZipFile(root / "image-region-factory-45_3.jar", "w", allowZip64=False) as archive:
    info = ZipInfo("ImageRegionFactoryProof.class", date_time=(1980, 1, 1, 0, 0, 0))
    info.create_system = 0
    archive.writestr(
        info,
        (classes / "ImageRegionFactoryProof.class").read_bytes(),
        compress_type=ZIP_STORED,
    )
