"""Prepare a fresh, relocatable WineCX candidate. Verification is a separate gate."""
from pathlib import Path
import subprocess
import sys
import tempfile

from wine_sources import ROOT, SPEC, apply, extract, fetch, verify


def run(*cmd):
    subprocess.run(cmd, check=True)


def prepare(work, cache):
    source = extract(cache, work)
    apply(source, 'winecx', 'core')
    archives = {k: fetch(cache, v) for k, v in SPEC['inputs'].items()}
    for name in ['support', 'media']:
        (work / name).mkdir()
    run('tar', '-xf', archives['support'], '-C', work / 'support', '--strip-components', '4',
        '--exclude', '*/lib/wine*', 'Wine Stable.app/Contents/Resources/wine/lib',
        'Wine Stable.app/Contents/Resources/wine/share/wine/gecko')
    run('tar', '-xf', archives['media'], '-C', work / 'media', '--strip-components', '5',
        'Wine Staging.app/Contents/Resources/wine/lib/GStreamer.framework')
    return archives


def build(root, runtime_id):
    verify()
    if runtime_id != SPEC['id']:
        raise ValueError('WineCX ID must match the manifest')
    root.mkdir(parents=True, exist_ok=True)
    work = Path(tempfile.mkdtemp(prefix='winecx-', dir=root))
    print(f'Build directory: {work}', flush=True)
    archives = prepare(work, root / 'sources')
    run('bash', ROOT / 'script/compile_winecx.sh', work)
    from assemble_winecx import assemble
    assemble(work, archives)
    run(sys.executable, ROOT / 'script/audit_winecx.py', work / 'install', '--prepare')
    candidate = work / runtime_id
    (work / 'install').rename(candidate)
    print(candidate)


if __name__ == '__main__':
    build(Path(sys.argv[1]).resolve(), sys.argv[2])
