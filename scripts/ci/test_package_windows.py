"""Portable unit tests of archive/checksum validation, using non-executable fixture bytes."""
import importlib.util
import pathlib
import tempfile
import unittest
import zipfile
import subprocess
import sys
import warnings

spec = importlib.util.spec_from_file_location("package_windows", pathlib.Path(__file__).with_name("package-windows.py"))
package = importlib.util.module_from_spec(spec)
spec.loader.exec_module(package)


class PackageTests(unittest.TestCase):
    def test_archive_layout_and_same_embedded_server(self):
        with tempfile.TemporaryDirectory() as name:
            folder = pathlib.Path(name)
            sources, binaries = folder / "sources", folder / "binaries"
            sources.mkdir()
            binaries.mkdir()
            for f in package.LICENSES:
                (sources / f).write_bytes(f"license fixture {f}".encode())
            for f in package.PROGRAMS:
                (binaries / f).write_bytes(f"non-executable fixture {f}".encode())
            archive = folder / "archive.zip"
            label = "fixture-target"
            package.archive_binaries(archive, label, binaries, sources)
            vsix = folder / "extension.vsix"
            with zipfile.ZipFile(vsix, "w") as z:
                z.write(binaries / "rattle-ls.exe", "extension/server/rattle-ls.exe")
                z.write(sources / "THIRD_PARTY_LICENSES.txt", "extension/THIRD_PARTY_LICENSES.txt")
            package.verify_bundle(archive, vsix, label, binaries, sources)
            entries = package.checksum_file(folder, [vsix, archive])
            self.assertEqual([x["name"] for x in entries], ["archive.zip", "extension.vsix"])
            self.assertEqual((folder / "SHA256SUMS").read_text(),
                             "".join(f'{x["sha256"]}  {x["name"]}\n' for x in entries))

            with zipfile.ZipFile(vsix, "w") as z:
                z.writestr("extension/server/rattle-ls.exe", b"different fixture")
                z.write(sources / "THIRD_PARTY_LICENSES.txt", "extension/THIRD_PARTY_LICENSES.txt")
            with self.assertRaisesRegex(ValueError, "VSIX server differs"):
                package.verify_bundle(archive, vsix, label, binaries, sources)

    def test_validator_rejects_duplicate_zip_entries_without_unzip(self):
        with tempfile.TemporaryDirectory() as name:
            vsix = pathlib.Path(name) / "duplicate.vsix"
            with warnings.catch_warnings():
                warnings.simplefilter("ignore", UserWarning)
                with zipfile.ZipFile(vsix, "w") as z:
                    z.writestr("extension/package.json", "{}")
                    z.writestr("extension/package.json", '{"version":"other"}')
            result = subprocess.run(
                ["node", str(package.ROOT / "scripts/check-vsix.mjs"),
                 str(vsix), "--python", sys.executable],
                capture_output=True, text=True, encoding="utf-8")
            self.assertNotEqual(result.returncode, 0)
            self.assertIn("VSIX contains duplicate entries", result.stderr)

    def test_archive_rejects_extra_files(self):
        with tempfile.TemporaryDirectory() as name:
            folder = pathlib.Path(name)
            archive, vsix = folder / "archive.zip", folder / "extension.vsix"
            with zipfile.ZipFile(archive, "w") as z:
                z.writestr("unrelated", b"fixture")
            with zipfile.ZipFile(vsix, "w"):
                pass
            with self.assertRaisesRegex(ValueError, "missing or extra"):
                package.verify_bundle(archive, vsix, "fixture-target", folder, folder)


if __name__ == "__main__":
    unittest.main()
