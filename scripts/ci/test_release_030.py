"""Small synthetic fixtures for the one-shot release read-only validation gate."""
import importlib.util
import io
import json
from pathlib import Path
import unittest
import warnings
import zipfile

spec = importlib.util.spec_from_file_location("release", Path(__file__).with_name("release-030.py"))
release = importlib.util.module_from_spec(spec)
spec.loader.exec_module(release)


class ReleaseTest(unittest.TestCase):
    def fixture(self):
        assets = {name: name.encode() for name in release.filenames(("win32-x64",))}
        receipt = dict(source_commit=release.WINDOWS_COMMIT, source_tree=release.SOURCE_TREE,
                       version=release.VERSION, target=release.TARGET["win32-x64"],
                       native_editing_smoke="passed", windows_proof_execution="unsupported (gate checked)",
                       artifacts=release.entries(assets))
        return assets, {**assets, "SHA256SUMS": release.sums(assets),
                        "build-receipt.json": json.dumps(receipt).encode()}

    def test_receipt_rejects_modified_file_and_wrong_tree(self):
        assets, bundle = self.fixture()
        args = (("win32-x64",), release.WINDOWS_COMMIT)
        self.assertEqual(release.check_receipt(bundle, *args), assets)
        bad = dict(bundle)
        bad[next(iter(assets))] = b"changed"
        with self.assertRaisesRegex(ValueError, "SHA256SUMS"):
            release.check_receipt(bad, *args)
        receipt = json.loads(bundle["build-receipt.json"])
        receipt["source_tree"] = "0" * 40
        bad = dict(bundle, **{"build-receipt.json": json.dumps(receipt).encode()})
        with self.assertRaisesRegex(ValueError, "source commit/tree"):
            release.check_receipt(bad, *args)

    def test_duplicate_outer_zip_rejected(self):
        b = io.BytesIO()
        with warnings.catch_warnings():
            warnings.simplefilter("ignore", UserWarning)
            with zipfile.ZipFile(b, "w") as z:
                z.writestr("a", "fixture")
                z.writestr("a", "duplicate")
        with self.assertRaisesRegex(ValueError, "duplicate ZIP"):
            release.checked_zip(b.getvalue())


if __name__ == "__main__":
    unittest.main()
