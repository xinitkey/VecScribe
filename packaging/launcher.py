"""Entry point of the stand-alone builds: a double click opens the interface."""

import sys

from plotscribe.cli import main

if __name__ == "__main__":
    code = main()
    if code and len(sys.argv) == 1 and sys.stdin and sys.stdin.isatty():
        input("Press Enter to close.")      # or the window is gone before it can be read
    sys.exit(code)
