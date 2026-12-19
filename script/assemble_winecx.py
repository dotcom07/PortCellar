"""Select only reviewed support libraries and their x86_64 dependency closures."""
from pathlib import Path
import shutil
import subprocess
from wine_sources import ROOT, SPEC, sha

# Files and license families for the locked input archives. Fail on new dependencies.
LICENSES = {
    'LGPL-3.0-or-later': 'gmp nettle hogweed idn2 unistring',
    'LGPL-2.1-or-later': 'gnutls tasn1 intl iconv glib gio gmodule gobject gstreamer gst avcodec avformat avfilter avutil swresample swscale mpg123',
    'MIT': 'MacportsLegacySupport ffi brotli p11-kit',
    'BSD': 'zstd bz2 ogg orc pcre2 theora vorbis vpx',
    'Apache-2.0': 'MoltenVK',
    'FTL': 'freetype',
    'Libpng': 'png',
    'Zlib': 'SDL2 z.',
}
PLUGINS = ('app coreelements typefindfunctions playback audioconvert audioresample '
           'videoconvertscale videorate videofilter ogg theora vorbis videotestsrc '
           'audiotestsrc wavparse isomp4 audioparsers videoparsersbad matroska vpx avi '
           'applemedia libav asf deinterlace id3demux mpg123').split()


def copy_libraries(src, dest, pending, records):
    done = set()
    while pending:
        name = pending.pop()
        if name in done:
            continue
        done.add(name)
        if dest.name == 'gst' and name == 'libMoltenVK.dylib' and (dest.parent / name).is_file():
            link = dest / name
            link.parent.mkdir(parents=True, exist_ok=True)
            if link.is_symlink() or link.exists():
                link.unlink()
            link.symlink_to(f'../{name}')
            continue
        file = (src / name).resolve(strict=True)
        if not file.is_relative_to(src.resolve()):
            raise ValueError(f'Library escaped input: {file}')
        base = Path(name).name
        license_id = next((key for key, names in LICENSES.items()
                           if any(base.startswith('lib' + prefix) for prefix in names.split())), None)
        if not license_id:
            raise ValueError(f'Unreviewed library: {name}')
        subprocess.run(['lipo', file, '-verify_arch', 'x86_64'], check=True)
        lines = subprocess.check_output(['otool', '-arch', 'x86_64', '-L', file], text=True)
        for line in lines.splitlines()[2:]:
            dep = line.strip().split(' (compatibility')[0]
            if dep.startswith(('/usr/lib/', '/System/Library/')):
                continue
            if not dep.startswith(('@rpath/', '@loader_path/')):
                raise ValueError(f'Unexpected dependency {file}: {dep}')
            pending.append(Path(dep).name)
        (dest / name).parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(file, dest / name)
        records.append(f'{(dest / name).relative_to(dest.parent if dest.name == "gst" else dest)}\t{license_id}\t{sha(file)}')


def deduplicate_winemetal(rt: Path):
    """Keep a single copy of each winemetal binary using internal relative symlinks.

    - x86_64-unix/winemetal.so (~31 MB) lives as the real file under lib/wine/x86_64-unix/
      so @rpath/winemac.so, @rpath/ntdll.so, dlopen, and codesign resolve directly;
      lib/dxmt/x86_64-unix/winemetal.so points to it via a relative symlink.
    - i386-windows/ and x86_64-windows/ winemetal.dll live as real files under lib/dxmt/
      so confined(lib/dxmt, ...) checks pass unchanged; lib/wine/<arch>/winemetal.dll
      points to them via relative symlinks.
    """
    lib = rt / 'lib'
    unix_dxmt = lib / 'dxmt/x86_64-unix/winemetal.so'
    unix_wine = lib / 'wine/x86_64-unix/winemetal.so'
    if unix_dxmt.exists() and not unix_dxmt.is_symlink():
        if not unix_wine.exists() or unix_wine.is_symlink():
            if unix_wine.is_symlink():
                unix_wine.unlink()
            shutil.move(str(unix_dxmt), str(unix_wine))
        else:
            if sha(unix_dxmt) != sha(unix_wine):
                raise ValueError('Mismatched winemetal.so copies between lib/dxmt and lib/wine')
            unix_dxmt.unlink()
        unix_dxmt.symlink_to('../../wine/x86_64-unix/winemetal.so')

    for arch in ('i386-windows', 'x86_64-windows'):
        dll_dxmt = lib / 'dxmt' / arch / 'winemetal.dll'
        dll_wine = lib / 'wine' / arch / 'winemetal.dll'
        if dll_dxmt.is_file() and not dll_dxmt.is_symlink():
            if dll_wine.is_symlink():
                dll_wine.unlink()
            elif dll_wine.exists():
                if sha(dll_dxmt) != sha(dll_wine):
                    raise ValueError(f'Mismatched {arch}/winemetal.dll between lib/dxmt and lib/wine')
                dll_wine.unlink()
            dll_wine.symlink_to(f'../../dxmt/{arch}/winemetal.dll')


def strip_wine_binaries(rt: Path):
    """Strip unneeded COFF/local symbols from built Wine PE DLLs and Mach-O modules.

    Leaves third-party support/media dylibs (recorded in licenses/libraries.tsv)
    and upstream DXMT/DXVK payloads untouched. Preserves Wine builtin stubs, PE
    exports/relocations/SEH tables, and Mach-O exported symbols (e.g. _macdrv_functions).
    """
    lib_wine = rt / 'lib/wine'
    for arch, candidates in (
        ('x86_64-windows', ('x86_64-w64-mingw32-strip', 'llvm-strip')),
        ('i386-windows', ('i686-w64-mingw32-strip', 'llvm-strip')),
    ):
        strip_bin = next((shutil.which(c) for c in candidates if shutil.which(c)), None)
        if not strip_bin:
            raise RuntimeError(f'No PE strip tool found for {arch} (tried {candidates})')
        arch_dir = lib_wine / arch
        if not arch_dir.is_dir():
            continue
        pe_files = []
        for p in sorted(arch_dir.iterdir()):
            if not p.is_file() or p.is_symlink():
                continue
            with p.open('rb') as f:
                hdr = f.read(4096)
            if hdr[:2] == b'MZ' and b'PE\x00\x00' in hdr:
                pe_files.append(str(p))
        for i in range(0, len(pe_files), 64):
            subprocess.run([strip_bin, '--strip-unneeded'] + pe_files[i:i + 64], check=True)

    # Strip local symbols from Wine-built Mach-O executables and unix modules, then re-sign.
    macho_targets = []
    for name in ('wine', 'wineserver'):
        p = rt / 'bin' / name
        if p.is_file() and not p.is_symlink():
            macho_targets.append(p)
    unix_dir = lib_wine / 'x86_64-unix'
    if unix_dir.is_dir():
        for p in sorted(unix_dir.iterdir()):
            if not p.is_file() or p.is_symlink() or p.name == 'winemetal.so':
                continue
            macho_targets.append(p)
    for p in macho_targets:
        subprocess.run(['strip', '-x', str(p)], check=True)
        subprocess.run(['codesign', '--force', '--sign', '-', str(p)], check=True)


def assemble(work, archives):
    rt = work / 'install'
    lib = rt / 'lib'
    records = ['file\tlicense family\tinput SHA-256']
    copy_libraries(work / 'support/lib', lib, ['libMoltenVK.dylib', 'libgnutls.30.dylib',
                   'libfreetype.6.dylib', 'libSDL2-2.0.0.dylib'], records)
    copy_libraries(work / 'media/GStreamer.framework/Versions/Current/lib', lib / 'gst',
                   [f'gstreamer-1.0/libgst{name}.dylib' for name in PLUGINS], records)
    (lib / 'gstreamer-1.0').symlink_to('gst/gstreamer-1.0')
    shutil.copytree(work / 'support/share/wine/gecko', rt / 'share/wine/gecko')
    mono = rt / 'share/wine/mono'
    mono.mkdir()
    subprocess.run(['tar', '-xf', archives['mono'], '-C', mono], check=True)
    if 'fonts' in archives:
        fonts_dir = rt / 'share/wine/fonts'
        fonts_dir.mkdir(parents=True, exist_ok=True)
        fonts_stage = work / 'fonts-stage'
        fonts_stage.mkdir(exist_ok=True)
        subprocess.run(['tar', '-xf', archives['fonts'], '-C', fonts_stage], check=True)
        installed_fonts = 0
        for ttf in sorted(fonts_stage.rglob('*.ttf')):
            shutil.copy2(ttf, fonts_dir / ttf.name)
            installed_fonts += 1
        if installed_fonts == 0:
            raise ValueError('No .ttf files found in fonts archive')
    for layer in ['dxmt', 'dxvk']:
        dest = lib / layer
        dest.mkdir()
        subprocess.run(['tar', '-xf', archives[layer], '-C', dest, '--strip-components', '1',
                        '--exclude', '*/aarch64-*'], check=True)
        (dest / 'component.toml').write_text(f'id = "{layer}"\nsha256 = "{sha(archives[layer])}"\n')
    for win_dir in ('x86_64-windows', 'i386-windows'):
        for vkd3d_dll in ('libvkd3d-1.dll', 'libvkd3d-shader-1.dll', 'libvkd3d-utils-1.dll'):
            dll_path = rt / 'lib/wine' / win_dir / vkd3d_dll
            if not dll_path.is_file():
                raise ValueError(f'Missing built vkd3d DLL: lib/wine/{win_dir}/{vkd3d_dll}')
            with dll_path.open('rb') as f:
                if b'Wine builtin DLL' not in f.read(4096):
                    raise ValueError(f'Missing Wine builtin signature on lib/wine/{win_dir}/{vkd3d_dll}')
    deduplicate_winemetal(rt)
    # Keep only runtime tools. Developer tools can link build-only dependencies.
    for file in (rt / 'bin').iterdir():
        if file.name not in ('wine', 'wineserver'):
            file.unlink()
    for name in ['include', 'share/man', 'lib/wine/i386-windows', 'lib/wine/x86_64-windows']:
        folder = rt / name
        if name.startswith('lib/'):
            for archive in folder.glob('*.a'):
                archive.unlink()
        elif folder.is_dir():
            shutil.rmtree(folder)
    strip_wine_binaries(rt)
    licenses = rt / 'licenses'
    shutil.copytree(ROOT / 'runtimes/cellar-runtime/licenses', licenses)
    for name in ('LICENSE', 'COPYING.LIB', 'AUTHORS'):
        shutil.copy2(work / 'sources/wine' / name, licenses / name)
    (licenses / 'libraries.tsv').write_text('\n'.join(records) + '\n')
    shutil.copy2(ROOT / 'THIRD_PARTY_NOTICES.md', rt)
    shutil.copy2(ROOT / 'runtimes/cellar-runtime/manifest.toml', rt)
    shutil.copy2(ROOT / 'runtimes/cellar-runtime/CORRESPONDING_SOURCE.md', rt)
    (rt / 'runtime.toml').write_text(f'id = "{SPEC["id"]}"\nsource_note = "WineCX {SPEC["wine"]["version"]}"\n')
