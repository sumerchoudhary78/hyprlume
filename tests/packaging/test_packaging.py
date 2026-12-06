"""Phase 4 packaging, session, systemd, and portal regression contracts."""
from pathlib import Path
import re
import subprocess
import unittest

ROOT = Path(__file__).resolve().parents[2]
PACKAGING = ROOT / "packaging"


class PackagingTests(unittest.TestCase):
    def test_cargo_and_pkgbuild_versions_match(self):
        cargo = (ROOT / "Cargo.toml").read_text()
        pkgbuild = (PACKAGING / "aur/PKGBUILD").read_text()
        cargo_ver = re.search(r'^version\s*=\s*"([^"]+)"', cargo, re.MULTILINE)
        pkg_ver = re.search(r"^pkgver=([^\s]+)", pkgbuild, re.MULTILINE)
        self.assertIsNotNone(cargo_ver)
        self.assertIsNotNone(pkg_ver)
        self.assertEqual(cargo_ver.group(1), pkg_ver.group(1))

    def test_session_launcher_syntax_and_dry_run(self):
        script = PACKAGING / "session/hyprlume-session"
        subprocess.run(["sh", "-n", str(script)], check=True)
        res = subprocess.run(
            ["sh", str(script), "--dry-run"],
            check=True,
            capture_output=True,
            text=True,
        )
        self.assertIn("hyprlume-comp --config", res.stdout)

    def test_systemd_units_and_desktop_have_no_legacy_refs(self):
        forbidden = ("hyprland", "quickshell", "qt6-", "sherpa-onnx", "hyprlume-daemon", "voice")
        files = [
            PACKAGING / "systemd/hyprlume-shell.service",
            PACKAGING / "systemd/hyprlume-session.target",
            PACKAGING / "portals/hyprlume-portals.conf",
            PACKAGING / "io.github.sumerchoudhary78.hyprlume.desktop",
            PACKAGING / "session/hyprlume.desktop",
            PACKAGING / "aur/PKGBUILD",
        ]
        for path in files:
            text = path.read_text().lower()
            for word in forbidden:
                self.assertNotIn(word, text, f"Legacy reference '{word}' found in {path.name}")

    def test_portals_use_gnome_and_gtk(self):
        text = (PACKAGING / "portals/hyprlume-portals.conf").read_text()
        self.assertIn("default=gtk", text)
        self.assertIn("org.freedesktop.impl.portal.ScreenCast=gnome", text)
        self.assertIn("org.freedesktop.impl.portal.Screenshot=gnome", text)

    def test_pkgbuild_installs_systemd_and_portals(self):
        pkgbuild = (PACKAGING / "aur/PKGBUILD").read_text()
        for expected in (
            "/usr/bin/hyprlume-shell",
            "/usr/bin/hyprlume-comp",
            "/usr/bin/hyprlume-session",
            "/usr/lib/systemd/user/hyprlume-shell.service",
            "/usr/lib/systemd/user/hyprlume-session.target",
            "/usr/share/xdg-desktop-portal/hyprlume-portals.conf",
        ):
            self.assertIn(expected, pkgbuild)


if __name__ == "__main__":
    unittest.main()
