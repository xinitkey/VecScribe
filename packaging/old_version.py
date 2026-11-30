"""Test build: PlotScribe that believes it is 0.0.1 and asks a local server for updates.

Built and used only by the release workflow (see update_check.py), never published.
"""

import os
import sys

import plotscribe

plotscribe.__version__ = "0.0.1"        # before anything else reads it

from plotscribe import cli, update      # noqa: E402

update.FEED = os.environ["PLOTSCRIBE_TEST_FEED"]
update.check_url = lambda url: None

if __name__ == "__main__":
    sys.exit(cli.main())
