"""Shared fixtures: no test may touch the user's real profile or fonts."""

import pytest


@pytest.fixture(autouse=True)
def _isolated_home(tmp_path, monkeypatch):
    monkeypatch.setenv("PLOTSCRIBE_HOME", str(tmp_path / "home"))
