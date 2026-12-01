"""The Windows programs must carry the logo, in every size, and their name and version: icon_check.py A.exe B.exe"""

import re
import struct
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent.parent / "src"))
from vecscribe import __version__  # noqa: E402

ico = (Path(__file__).parent / "vecscribe.ico").read_bytes()
count = struct.unpack_from("<HHH", ico)[2]
for name in sys.argv[1:]:
    program = Path(name).read_bytes()
    for i in range(count):
        width, _, _, _, _, _, size, offset = struct.unpack_from("<BBBBHHII", ico, 6 + 16 * i)
        assert ico[offset:offset + size] in program, f"{name} has no icon of {width or 256} pixels"
    for key, value in (("ProductName", "VecScribe"), ("ProductVersion", __version__)):
        pattern = re.escape(key.encode("utf-16-le")) + b"\0\0(\0\0)?" + re.escape(value.encode("utf-16-le"))
        assert re.search(pattern, program), f"{name} does not say {key} {value}"      # UTF-16, padded
    print(f"{name}: the logo in {count} sizes, VecScribe {__version__}")
