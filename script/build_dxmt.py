#!/usr/bin/env python3
"""Verify, prepare, and build the patched LGPL DXMT source queue for PortCellar.

Adapted from Recall's build_portable_dxmt.py (Copyright 2026 Joshua Asher Nelson,
Apache-2.0). Always builds with `-Denable_d3d12=false` so PortCellar's LGPL
vkd3d 1.18 Direct3D 12 builtins remain active.

Usage:
  python3 script/build_dxmt.py verify-manifest
  python3 script/build_dxmt.py prepare-source --workspace DIR
  python3 script/build_dxmt.py build --workspace DIR --wine-build DIR \\
      --llvm-mingw DIR --native-llvm DIR [--signing-dir DIR] [--output TAR.GZ]
"""
import argparse
import hashlib
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tomllib

import sign_pe

ROOT = Path(__file__).resolve().parents[1]
MANIFEST_PATH = ROOT / 'runtimes/dxmt/manifest.toml'


def sha256_file(path: Path) -> str:
    with path.open('rb') as f:
        return hashlib.file_digest(f, 'sha256').hexdigest()


def load_manifest() -> dict:
    return tomllib.loads(MANIFEST_PATH.read_text())


def verify_manifest() -> dict:
    spec = load_manifest()
    seen, orders = set(), set()
    patches = spec.get('patches', [])
    if not patches:
        raise ValueError('No DXMT patches declared in manifest')
    for p in patches:
        path = (ROOT / p['path']).resolve()
        if (
            not path.is_relative_to(ROOT / 'runtimes/dxmt/patches')
            or not path.is_file()
            or p['id'] in seen
            or p['order'] in orders
            or sha256_file(path) != p['sha256']
        ):
            raise ValueError(f"Invalid DXMT patch record: {p.get('id')}")
        seen.add(p['id'])
        orders.add(p['order'])
    print(f'Validated {len(seen)} DXMT patch records')
    return spec


def run(*args, **kwargs):
    subprocess.run([str(a) for a in args], check=True, **kwargs)


def prepare_source(workspace: Path) -> Path:
    spec = verify_manifest()
    src_spec = spec['source']
    source = workspace / 'dxmt-source'
    if not source.exists():
        run('git', 'clone', '--no-checkout', src_spec['repository'], source)
    current = subprocess.check_output(['git', '-C', str(source), 'rev-parse', 'HEAD'], text=True).strip()
    if current != src_spec['commit']:
        run('git', '-C', source, 'fetch', '--depth', '1', 'origin', src_spec['commit'])
        run('git', '-C', source, 'checkout', '--detach', src_spec['commit'])
    run('git', '-C', source, 'submodule', 'update', '--init', '--recursive')

    hdr = subprocess.check_output(
        ['git', '-C', str(source / 'include/native/directx'), 'rev-parse', 'HEAD'], text=True
    ).strip()
    if hdr != src_spec['directx_headers_commit']:
        raise ValueError(f'DirectX headers commit mismatch: {hdr}')
    nvapi = subprocess.check_output(
        ['git', '-C', str(source / 'external/nvapi'), 'rev-parse', 'HEAD'], text=True
    ).strip()
    if nvapi != src_spec['nvapi_commit']:
        raise ValueError(f'NVAPI headers commit mismatch: {nvapi}')

    for p in sorted(spec['patches'], key=lambda item: item['order']):
        patch_path = ROOT / p['path']
        check = subprocess.run(['git', 'apply', '--check', str(patch_path)], cwd=source, capture_output=True)
        if check.returncode == 0:
            run('git', 'apply', patch_path, cwd=source)
            print(f"Applied {p['id']}")
        else:
            rev = subprocess.run(
                ['git', 'apply', '--reverse', '--check', str(patch_path)], cwd=source, capture_output=True
            )
            if rev.returncode != 0:
                raise RuntimeError(f"Patch {p['id']} failed to apply: {check.stderr.decode()}")
            print(f"Already applied {p['id']}")
    return source


def build_dxmt(args) -> Path:
    spec = verify_manifest()
    workspace = args.workspace.resolve()
    workspace.mkdir(parents=True, exist_ok=True)
    source = prepare_source(workspace)
    builddir = workspace / 'dxmt-build'
    install = workspace / 'dxmt-install'
    signing = args.signing_dir.resolve()
    if not (signing / sign_pe.KEY).is_file():
        sign_pe.create_certificate(signing)

    wrapper = source / 'portable_metal.py'
    shutil.copy2(ROOT / 'script/portable_metal.py', wrapper)
    wrapper.chmod(0o755)

    meson_bin = shutil.which('meson')
    if not meson_bin:
        raise SystemExit('meson not found in PATH (brew install meson ninja)')

    env = os.environ.copy()
    env.pop('DESTDIR', None)
    env['PATH'] = ':'.join([
        str(args.llvm_mingw.resolve() / 'bin'),
        str(Path(meson_bin).parent),
        '/opt/homebrew/bin',
        '/usr/bin',
        '/bin',
        '/usr/sbin',
        '/sbin',
    ])

    setup = [
        meson_bin,
        'setup',
        builddir,
        source,
        '--cross-file',
        source / 'build-win64.txt',
        '--buildtype=release',
        '--prefix',
        install,
        '--strip',
        f'-Dnative_llvm_path={args.native_llvm.resolve()}',
        f'-Dwine_build_path={args.wine_build.resolve()}',
        *spec['source']['meson_options'],
    ]
    if (builddir / 'meson-private/coredata.dat').exists():
        setup.append('--reconfigure')
    run(*setup, env=env)
    run(meson_bin, 'compile', '-C', builddir, '-j', str(args.jobs), env=env)
    run(meson_bin, 'install', '-C', builddir, '--no-rebuild', env=env)

    # NVIDIA's NGX loader requires an Authenticode-signed nvngx.dll under Wine.
    nvngx = install / 'x86_64-windows/nvngx.dll'
    if nvngx.is_file():
        sign_pe.sign(signing, nvngx, nvngx)
        if not sign_pe.check(nvngx, signing):
            raise RuntimeError('nvngx.dll Authenticode verification failed')

    # Never emit a d3d12.dll stub that could shadow PortCellar's vkd3d 1.18 D3D12.
    for stub in (install / 'x86_64-windows/d3d12.dll', install / 'i386-windows/d3d12.dll'):
        if stub.exists():
            stub.unlink()

    if args.output:
        out = args.output.resolve()
        out.parent.mkdir(parents=True, exist_ok=True)
        run('tar', '-czf', out, '-C', workspace, 'dxmt-install')
        print(f'{sha256_file(out)}  {out.name}')
    return install


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest='command', required=True)
    sub.add_parser('verify-manifest')

    p_prep = sub.add_parser('prepare-source')
    p_prep.add_argument('--workspace', type=Path, required=True)

    p_build = sub.add_parser('build')
    p_build.add_argument('--workspace', type=Path, required=True)
    p_build.add_argument('--wine-build', type=Path, required=True)
    p_build.add_argument('--llvm-mingw', type=Path, required=True)
    p_build.add_argument('--native-llvm', type=Path, required=True)
    p_build.add_argument('--signing-dir', type=Path, default=ROOT / '.portcellar/signing/dxmt-nvngx')
    p_build.add_argument('--jobs', type=int, default=4)
    p_build.add_argument('--output', type=Path, default=None)

    args = parser.parse_args()
    if args.command == 'verify-manifest':
        verify_manifest()
    elif args.command == 'prepare-source':
        args.workspace.mkdir(parents=True, exist_ok=True)
        prepare_source(args.workspace.resolve())
    else:
        build_dxmt(args)


if __name__ == '__main__':
    main()
