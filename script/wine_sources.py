"""Verify locked inputs and apply a single version-specific Wine patch queue."""
import hashlib
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import tomllib

ROOT = Path(__file__).resolve().parents[1]
SPEC = tomllib.loads((ROOT / 'runtimes/cellar-runtime/manifest.toml').read_text())
WINE = SPEC['wine']


def sha(path):
    with path.open('rb') as f:
        return hashlib.file_digest(f, 'sha256').hexdigest()


def fetch(cache, spec):
    url = spec.get('url') or spec['upstream_source_tarball']
    cache.mkdir(parents=True, exist_ok=True)
    dest = cache / url.split('/')[-1]
    if not dest.exists():
        with tempfile.NamedTemporaryFile(dir=cache) as tmp:
            subprocess.run(['curl', '-qfsSL', '--proto', '=https', '--proto-redir', '=https',
                            '--retry', '2', '-o', tmp.name, url], check=True)
            if sha(Path(tmp.name)) != spec['sha256']:
                raise ValueError(f'Unexpected SHA-256 for {url}')
            os.link(tmp.name, dest)
    if sha(dest) != spec['sha256']:
        raise ValueError(f'Invalid cached archive: {dest}')
    return dest


def verify():
    seen, orders = set(), set()
    for p in SPEC['patches']:
        path = (ROOT / p['path']).resolve()
        key = p['queue'], p['target_base'], p['order']
        if (not path.is_relative_to(ROOT / 'runtimes/wine/patches') or
                p['id'] in seen or key in orders or sha(path) != p['sha256'] or
                not p['retire_when'].strip() or not p['test_record'].strip() or
                p['queue'] not in ('upstream', 'downstream', 'winecx') or
                p['tier'] not in ('core', 'opt-in')):
            raise ValueError(f"Invalid patch record: {p['id']}")
        if p['queue'] == 'winecx' and (p['target_base'] != 'winecx-' + WINE['version']
                                      or p['id'] in WINE['provided']):
            raise ValueError(f"Unexpected WineCX patch: {p['id']}")
        seen.add(p['id'])
        orders.add(key)
    print(f'Validated {len(seen)} patch records')


def apply(tree, queue, tier):
    version = (tree / 'VERSION').read_text().strip().removeprefix('Wine version ')
    if queue == 'winecx':
        if version != WINE['wine_version'] or not (tree / 'server/msync.c').is_file():
            raise ValueError('Wrong WineCX source')
        target = 'winecx-' + WINE['version']
    else:
        target = 'wine-' + version
    selected = [p for p in SPEC['patches'] if p['queue'] == queue and
                p['target_base'] == target and tier in ('all', p['tier'])]
    if not selected:
        raise ValueError(f'No patches for {queue} {target} {tier}')
    # A source tree under an ignored checkout must not inherit its Git work tree.
    env = dict(os.environ, GIT_CEILING_DIRECTORIES=str(tree.resolve().parent))
    for p in sorted(selected, key=lambda item: item['order']):
        cmd = ['git', 'apply', '--no-index', str(ROOT / p['path'])]
        if subprocess.run(cmd + ['--reverse', '--check'], cwd=tree, env=env,
                          stderr=subprocess.DEVNULL).returncode == 0:
            raise ValueError(f"Already included, review and retire {p['id']}")
        subprocess.run(cmd + ['--check'], cwd=tree, env=env, check=True)
        subprocess.run(cmd, cwd=tree, env=env, check=True)
        print(f"Applied {p['id']} to {target}")


def extract(cache, dest):
    archive = fetch(cache, WINE)
    dest.mkdir(parents=True, exist_ok=True)
    if (dest / 'sources/wine').exists() or (dest / 'sources/vkd3d').exists():
        raise ValueError(f'Refusing to overlay existing sources in {dest}')
    subprocess.run(['tar', '-xf', archive, '-C', dest, 'sources/wine', 'sources/vkd3d'], check=True)
    return dest / 'sources/wine'


if __name__ == '__main__':
    mode, root, src, tier = sys.argv[1:]
    verify()
    cache = Path(root).resolve() / 'sources'
    if mode == 'fetch-winecx':
        print(extract(cache, Path(src) if src else cache / ('winecx-' + WINE['version'])))
    elif mode == 'check-winecx':
        with tempfile.TemporaryDirectory() as tmp:
            apply(extract(cache, Path(tmp)), 'winecx', 'core')
    elif mode in ('check-patches', 'apply-patches'):
        if not src:
            raise ValueError('--wine-source is required')
        tree = Path(src).resolve()
        queue = 'winecx' if (tree / 'server/msync.c').is_file() else 'upstream'
        if mode == 'check-patches':
            with tempfile.TemporaryDirectory() as tmp:
                copy = Path(tmp) / 'wine'
                shutil.copytree(tree, copy, symlinks=True, ignore=shutil.ignore_patterns('.git'))
                apply(copy, queue, tier)
        else:
            apply(tree, queue, tier)
