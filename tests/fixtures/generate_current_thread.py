# SPDX-License-Identifier: GPL-3.0-only
"""Package the original currentThread identity proof without compiler helpers."""

from pathlib import Path
from sys import argv
from zipfile import ZIP_STORED, ZipFile, ZipInfo

classes = Path(argv[1])
archive_path = Path(__file__).with_name("current-thread-45_3.jar")
with ZipFile(archive_path, "w", allowZip64=False) as archive:
    for filename in ("CurrentThreadProof.class", "CurrentThreadWorker.class"):
        contents = (classes / filename).read_bytes()
        if contents[:8] != bytes.fromhex("cafebabe0003002d"):
            raise ValueError(f"{filename} is not a version 45.3 class file")
        info = ZipInfo(filename, date_time=(1980, 1, 1, 0, 0, 0))
        info.create_system = 0
        archive.writestr(info, contents, compress_type=ZIP_STORED)
