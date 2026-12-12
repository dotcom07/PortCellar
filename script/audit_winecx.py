"""Reject foreign libraries, non-relocatable paths and unexpected architectures."""
from pathlib import Path
import subprocess
import sys

root = Path(sys.argv[1]).resolve()
unix = root / 'lib/wine/x86_64-unix'
count = 0
for p in root.rglob('*'):
    if p.name.lower() in {'apple_gptk', 'd3dmetal.framework', 'libd3dshared.dylib', 'cxcompatdb.so', 'crossover.tie'}:
        raise ValueError(f'Prohibited component: {p}')
    if p.is_symlink():
        if not p.resolve(strict=True).is_relative_to(root):
            raise ValueError(f'External symlink: {p}')
        continue
    if not p.is_file():
        continue
    with p.open('rb') as f:
        magic = f.read(4)
    if magic not in (b'\xcf\xfa\xed\xfe', b'\xca\xfe\xba\xbe', b'\xca\xfe\xba\xbf', b'\xce\xfa\xed\xfe'):
        continue
    if magic == b'\xca\xfe\xba\xbe' and p.suffix == '.class':
        continue
    subprocess.run(['lipo', p, '-verify_arch', 'x86_64'], check=True)
    deps = subprocess.check_output(['otool', '-arch', 'x86_64', '-L', p], text=True)
    commands = subprocess.check_output(['otool', '-arch', 'x86_64', '-l', p], text=True)
    if 'path /opt/local/lib (offset' in commands and '--prepare' in sys.argv:
        subprocess.run(['install_name_tool', '-delete_rpath', '/opt/local/lib', p], check=True)
        subprocess.run(['codesign', '--force', '--sign', '-', p], check=True)
        commands = subprocess.check_output(['otool', '-arch', 'x86_64', '-l', p], text=True)
    for line in commands.splitlines():
        if line.strip().startswith('path ') and not line.strip().startswith(('path @loader_path', 'path @executable_path')):
            raise ValueError(f'External rpath {p}: {line}')
    for line in deps.splitlines()[1:]:
        name = line.strip().split(' (compatibility')[0]
        if name.startswith(('/System/Library/', '/usr/lib/')) or Path(name).name == p.name:
            continue
        if p.suffix == '.dylib' and line == deps.splitlines()[1]:
            continue  # LC_ID_DYLIB
        if not name.startswith(('@loader_path/', '@rpath/')):
            raise ValueError(f'Non-relocatable {p}: {name}')
        if not any((d / Path(name).name).is_file() for d in (p.parent, unix, root/'lib', root/'lib/gst')):
            raise ValueError(f'Unresolved {p}: {name}')
    count += 1
dxmt_unix = root / 'lib/dxmt/x86_64-unix/winemetal.so'
wine_unix = root / 'lib/wine/x86_64-unix/winemetal.so'
if dxmt_unix.exists() and wine_unix.exists() and not dxmt_unix.is_symlink() and not wine_unix.is_symlink():
    raise ValueError('Duplicate winemetal.so copies found in lib/dxmt and lib/wine; deduplicate with a relative symlink')
print(f'Audited {count} x86_64 Mach-O files')
