# SPDX-License-Identifier: Apache-2.0
"""Full notices include excluded first-party packages and distinguish local package roles."""
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import documentation_notices


class FullNotices(unittest.TestCase):
    def test_unpublished_local_packages_keep_their_own_roles_and_license_sources(self):
        root = Path(self.enterContext(tempfile.TemporaryDirectory())).resolve()
        for path in ("LICENSE", "NOTICE", "vendor/image/LICENSE", "vendor/zune-jpeg/LICENSE",
                     "sysroot/share/doc/rust/COPYRIGHT-library.html", "sysroot/share/doc/rust/licenses/MIT.txt"):
            file = root / path
            file.parent.mkdir(parents=True, exist_ok=True)
            file.write_text(f"Original text of {path}\n", encoding="utf-8")
        (root / "licenses").mkdir()
        (root / "licenses/supplemental.json").write_text('{"format":1,"packages":[]}', encoding="utf-8")
        (root / "Cargo.toml").write_text('[workspace.package]\nversion = "2.0.1"\n', encoding="utf-8")

        local_packages = {
            "regen-site-images": ("providers/site-images", "Apache-2.0", "workspace helper package"),
            "regen-vendor-image": ("vendor/image", "MIT", "vendored fork"),
            "regen-vendor-zune-jpeg": ("vendor/zune-jpeg", "MIT", "vendored fork"),
            "site-images-alloc-meter": ("providers/site-images/tests/alloc-meter", "Apache-2.0", "workspace test package"),
        }
        packages = []
        for name, (directory, license_id, _) in local_packages.items():
            manifest = root / directory / "Cargo.toml"
            manifest.parent.mkdir(parents=True, exist_ok=True)
            packages.append({"id": name, "name": name, "version": "0.1.0", "source": None,
                             "manifest_path": str(manifest), "license": license_id, "publish": []})
        metadata = {"packages": packages, "workspace_members": ["regen-site-images"]}
        destination = root / "output"
        with patch.object(documentation_notices, "ROOT", root / "licenses" / ".."), patch.object(
            documentation_notices.subprocess, "check_output",
            side_effect=[json.dumps(metadata), "regen-site-images v0.1.0|\n", str(root / "sysroot")],
        ):
            documentation_notices.collect_licenses(destination, "x86_64-unknown-linux-gnu", environment={}, selected_only=False)

        inventory = json.loads((destination / "inventory.json").read_bytes())
        observed = {package["name"]: package for package in inventory["packages"]}
        self.assertEqual(observed.keys(), local_packages.keys())
        for name, (directory, license_id, role) in local_packages.items():
            with self.subTest(package=name):
                package = observed[name]
                self.assertEqual((package["license"], package["source"]), (license_id, role))
                original = {"LICENSE": directory + "/LICENSE"} if role == "vendored fork" else {
                    "workspace/LICENSE": "LICENSE", "workspace/NOTICE": "NOTICE"}
                copied = {path: (destination / path).read_bytes() for path in package["notices"]}
                self.assertEqual(copied, {f"crates/{name}-0.1.0/{path}": (root / source).read_bytes()
                                          for path, source in original.items()})
