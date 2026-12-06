#!/usr/bin/env python3
"""Check the Hyprlume session entry, launcher guards and dry-run plan."""
import configparser
import os
from pathlib import Path
import re
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1] / "packaging/session"
SCRIPT = ROOT / "hyprlume-session"


def entry(name):
    parser = configparser.ConfigParser(interpolation=None)
    parser.read(ROOT / name)
    return parser["Desktop Entry"]


def invoke(*args, env):
    return subprocess.run(
        ["sh", str(SCRIPT), *args], capture_output=True, text=True, env=env, check=False
    )


def check():
    desktop = entry("hyprlume.desktop")
    assert desktop["Exec"] == "/usr/bin/hyprlume-session", desktop["Exec"]
    assert desktop["TryExec"] == desktop["Exec"], desktop["TryExec"]

    with tempfile.TemporaryDirectory(prefix="hyprlume-session-") as temporary:
        home = Path(temporary)
        env = dict(os.environ, XDG_CONFIG_HOME=str(home))

        plan = invoke("--dry-run", env=env)
        assert plan.returncode == 0, plan.stderr
        assert plan.stdout.strip().startswith("/usr/bin/hyprlume-comp --session"), plan.stdout
        config = re.search(r"--config (\S+)$", plan.stdout.strip())
        if config is not None:
            assert Path(config.group(1)).is_file(), plan.stdout

        fixture = home / "hyprlume/hyprlume-comp.kdl"
        fixture.parent.mkdir(parents=True)
        fixture.write_text("// fixture\n")
        plan = invoke("--dry-run", env=env)
        assert plan.stdout.strip() == f"/usr/bin/hyprlume-comp --session --config {fixture}", plan.stdout

        assert invoke("--services", env=env).returncode == 2

    print("SESSION PASS: login entry, --session launch, optional --config and argument guards")


if __name__ == "__main__":
    check()
