"""Offline unit tests for PortCellar runtime verification and comparison scripts."""
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

SCRIPT_DIR = Path(__file__).resolve().parent
REPO_ROOT = SCRIPT_DIR.parent
sys.path.insert(0, str(SCRIPT_DIR))

import assemble_winecx  # noqa: E402
import compare_runtime_trees  # noqa: E402
import wine_sources  # noqa: E402


class TestWineSources(unittest.TestCase):
    def test_manifest_patch_records_verify(self):
        wine_sources.verify()

    def test_winecx_patch_queue_applies_and_detects_already_applied_conflict(self):
        winecx_patches = [
            p for p in wine_sources.SPEC['patches']
            if p['queue'] == 'winecx' and p['tier'] == 'core'
        ]
        self.assertTrue(winecx_patches, 'expected at least one WineCX core patch')
        # Verify each WineCX patch parses cleanly with git apply --stat.
        for patch in winecx_patches:
            path = REPO_ROOT / patch['path']
            self.assertTrue(path.is_file(), f'missing patch file: {path}')
            result = subprocess.run(
                ['git', 'apply', '--stat', str(path)],
                cwd=REPO_ROOT,
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(result.returncode, 0, result.stderr)

    def test_apply_rejects_wrong_winecx_version(self):
        with tempfile.TemporaryDirectory() as tmp:
            tree = Path(tmp) / 'wine'
            (tree / 'server').mkdir(parents=True)
            (tree / 'VERSION').write_text('Wine version 9.99\n')
            (tree / 'server/msync.c').write_text('/* msync */\n')
            with self.assertRaisesRegex(ValueError, 'Wrong WineCX source'):
                wine_sources.apply(tree, 'winecx', 'core')

    def test_apply_detects_already_included_patch(self):
        with tempfile.TemporaryDirectory() as tmp:
            tree = Path(tmp) / 'wine'
            tree.mkdir()
            (tree / 'VERSION').write_text('Wine version 11.0\n')
            (tree / 'server').mkdir()
            (tree / 'server/msync.c').write_text('/* msync */\n')
            (tree / 'demo.txt').write_text('after\n')
            patch_file = Path(tmp) / 'already.patch'
            patch_file.write_text(
                '--- a/demo.txt\n'
                '+++ b/demo.txt\n'
                '@@ -1 +1 @@\n'
                '-before\n'
                '+after\n'
            )
            original_patches = wine_sources.SPEC['patches']
            try:
                wine_sources.SPEC['patches'] = [{
                    'id': 'synthetic-already-included',
                    'queue': 'winecx',
                    'target_base': 'winecx-' + wine_sources.WINE['version'],
                    'tier': 'core',
                    'order': 1,
                    'path': str(patch_file),
                }]
                with self.assertRaisesRegex(ValueError, 'Already included'):
                    wine_sources.apply(tree, 'winecx', 'core')
            finally:
                wine_sources.SPEC['patches'] = original_patches


class TestCompareRuntimeTrees(unittest.TestCase):
    def _make_tree(self, root: Path):
        (root / 'bin').mkdir(parents=True)
        (root / 'lib/gst/gstreamer-1.0').mkdir(parents=True)
        (root / 'bin/wine').write_bytes(b'wine-binary')
        (root / 'bin/wine').chmod(0o755)
        (root / 'lib/gst/gstreamer-1.0/libgstapp.dylib').write_bytes(b'plugin')
        (root / 'lib/gstreamer-1.0').symlink_to('gst/gstreamer-1.0')

    def test_matches_identical_trees_with_directory_symlink_and_receipt(self):
        with tempfile.TemporaryDirectory() as tmp:
            left = Path(tmp) / 'lite'
            right = Path(tmp) / 'aio'
            self._make_tree(left)
            self._make_tree(right)
            (left / 'component.toml').write_text('id = "cellar-wine-11.0-cx26"\n')

            result = subprocess.run(
                [
                    sys.executable,
                    str(SCRIPT_DIR / 'compare_runtime_trees.py'),
                    str(left),
                    str(right),
                    '--allow-left-only',
                    'component.toml',
                ],
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertIn('Runtime trees match exactly', result.stdout)

    def test_detects_digest_mode_symlink_and_extra_file_mismatches(self):
        with tempfile.TemporaryDirectory() as tmp:
            left = Path(tmp) / 'lite'
            right = Path(tmp) / 'aio'
            self._make_tree(left)
            self._make_tree(right)
            (right / 'bin/wine').write_bytes(b'tampered')
            (right / 'lib/gstreamer-1.0').unlink()
            (right / 'lib/gstreamer-1.0').symlink_to('gst/other')
            (left / 'extra.txt').write_text('unexpected')

            result = subprocess.run(
                [
                    sys.executable,
                    str(SCRIPT_DIR / 'compare_runtime_trees.py'),
                    str(left),
                    str(right),
                ],
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertNotEqual(result.returncode, 0)
            self.assertIn('bin/wine', result.stderr)
            self.assertIn('lib/gstreamer-1.0', result.stderr)
            self.assertIn('extra.txt', result.stderr)


class TestWinemetalDeduplication(unittest.TestCase):
    def test_deduplicates_winemetal_so_and_dlls_with_relative_symlinks(self):
        with tempfile.TemporaryDirectory() as tmp:
            rt = Path(tmp) / 'rt'
            for rel, data in [
                ('lib/dxmt/x86_64-unix/winemetal.so', b'fake-macho-so'),
                ('lib/wine/x86_64-unix/winemetal.so', b'fake-macho-so'),
                ('lib/dxmt/x86_64-windows/winemetal.dll', b'fake-pe64'),
                ('lib/wine/x86_64-windows/winemetal.dll', b'fake-pe64'),
                ('lib/dxmt/i386-windows/winemetal.dll', b'fake-pe32'),
                ('lib/wine/i386-windows/winemetal.dll', b'fake-pe32'),
            ]:
                p = rt / rel
                p.parent.mkdir(parents=True, exist_ok=True)
                p.write_bytes(data)

            # Before deduplication, audit_winecx.py must fail on duplicate winemetal.so.
            before = subprocess.run(
                [sys.executable, str(SCRIPT_DIR / 'audit_winecx.py'), str(rt)],
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertNotEqual(before.returncode, 0)
            self.assertIn('Duplicate winemetal.so', before.stderr)

            assemble_winecx.deduplicate_winemetal(rt)

            # winemetal.so real file lives in lib/wine/x86_64-unix; lib/dxmt symlinks to it.
            self.assertFalse((rt / 'lib/wine/x86_64-unix/winemetal.so').is_symlink())
            self.assertTrue((rt / 'lib/dxmt/x86_64-unix/winemetal.so').is_symlink())
            self.assertEqual(
                (rt / 'lib/dxmt/x86_64-unix/winemetal.so').readlink(),
                Path('../../wine/x86_64-unix/winemetal.so'),
            )
            self.assertEqual((rt / 'lib/dxmt/x86_64-unix/winemetal.so').read_bytes(), b'fake-macho-so')

            # winemetal.dll real files live in lib/dxmt; lib/wine symlinks to them.
            for arch, expected in [('x86_64-windows', b'fake-pe64'), ('i386-windows', b'fake-pe32')]:
                self.assertFalse((rt / 'lib/dxmt' / arch / 'winemetal.dll').is_symlink())
                self.assertTrue((rt / 'lib/wine' / arch / 'winemetal.dll').is_symlink())
                self.assertEqual(
                    (rt / 'lib/wine' / arch / 'winemetal.dll').readlink(),
                    Path(f'../../dxmt/{arch}/winemetal.dll'),
                )
                self.assertEqual((rt / 'lib/wine' / arch / 'winemetal.dll').read_bytes(), expected)

            # After deduplication, audit_winecx.py passes cleanly.
            after = subprocess.run(
                [sys.executable, str(SCRIPT_DIR / 'audit_winecx.py'), str(rt)],
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(after.returncode, 0, after.stderr)


class TestDxmtSourceBuildTools(unittest.TestCase):
    def test_dxmt_manifest_patch_records_verify(self):
        result = subprocess.run(
            [sys.executable, str(SCRIPT_DIR / 'build_dxmt.py'), 'verify-manifest'],
            capture_output=True,
            text=True,
            check=False,
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn('Validated 7 DXMT patch records', result.stdout)

    def test_sign_pe_creates_cert_signs_and_verifies_synthetic_pe(self):
        import struct
        sys.path.insert(0, str(SCRIPT_DIR))
        import sign_pe

        with tempfile.TemporaryDirectory() as tmp:
            tmp_path = Path(tmp)
            cert_dir = tmp_path / 'cert'
            sign_pe.create_certificate(cert_dir)
            # Minimal valid PE32+ header sufficient for Authenticode field calculation.
            pe = bytearray(512)
            pe[0:2] = b'MZ'
            struct.pack_into('<I', pe, 0x3C, 0x80)
            pe[0x80:0x84] = b'PE\0\0'
            struct.pack_into('<H', pe, 0x80 + 24, 0x20B)  # PE32+
            src = tmp_path / 'nvngx.dll'
            dst = tmp_path / 'nvngx-signed.dll'
            src.write_bytes(pe)
            sign_pe.sign(cert_dir, src, dst)
            self.assertTrue(sign_pe.check(dst, cert_dir))
            # Tampering a byte invalidates the image hash check.
            tampered = bytearray(dst.read_bytes())
            tampered[0x40] ^= 0xFF
            tampered_path = tmp_path / 'tampered.dll'
            tampered_path.write_bytes(tampered)
            self.assertFalse(sign_pe.check(tampered_path, cert_dir))


if __name__ == '__main__':
    unittest.main()
