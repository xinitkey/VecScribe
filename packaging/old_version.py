"""Test build: the Python VecScribe that believes it is 0.0.1 and asks a local server for updates.

Built and used only by the workflow (see update_check.py), never published.
"""

import json
import os
import sys
from pathlib import Path

import vecscribe

vecscribe.__version__ = "0.0.1"        # before anything else reads it

from vecscribe import update      # noqa: E402

update.FEED = os.environ["VECSCRIBE_TEST_FEED"]
update.check_url = lambda url: None
if program := os.environ.get("VECSCRIBE_TEST_PROGRAM"):     # run from the sources: the file that stands for the build
    update.running_program = lambda: Path(program)


def tell(path, command, env):
    """Stands for ``os.execve``: writes down what would be started."""
    Path(os.environ["VECSCRIBE_TEST_COMMAND"]).write_text(json.dumps([path, command]), "utf-8")
    sys.exit(0)


if os.environ.get("VECSCRIBE_TEST_COMMAND"):
    os.execve = tell

from vecscribe import cli      # noqa: E402

if __name__ == "__main__":
    sys.exit(cli.main())
