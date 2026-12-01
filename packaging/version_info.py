"""Write the version resource of the Windows programs: version_info.py OUT.txt "description" """

import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent.parent / "src"))
from vecscribe import __version__  # noqa: E402

out, description = Path(sys.argv[1]), sys.argv[2]
numbers = (list(map(int, __version__.split("."))) + [0] * 4)[:4]
tuple4 = tuple(numbers)
text = f"""VSVersionInfo(
  ffi=FixedFileInfo(filevers={tuple4}, prodvers={tuple4}, mask=0x3f, flags=0x0, OS=0x40004, fileType=0x1, subtype=0x0, date=(0, 0)),
  kids=[
    StringFileInfo([StringTable("040904B0", [
      StringStruct("CompanyName", "VecScribe project"),
      StringStruct("FileDescription", {description!r}),
      StringStruct("FileVersion", "{__version__}"),
      StringStruct("InternalName", "VecScribe"),
      StringStruct("LegalCopyright", "MIT License. Copyright (c) 2026 xinitkey and VecScribe contributors"),
      StringStruct("OriginalFilename", "VecScribe.exe"),
      StringStruct("ProductName", "VecScribe"),
      StringStruct("ProductVersion", "{__version__}")])]),
    VarFileInfo([VarStruct("Translation", [1033, 1200])])])
"""
out.write_text(text, "utf-8")
print(f"{out}: VecScribe {__version__}")
