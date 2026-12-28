"""Portable unit tests of archive/checksum validation, using non-executable fixture bytes."""
import importlib.util
import pathlib
import tempfile
import unittest
import zipfile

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
