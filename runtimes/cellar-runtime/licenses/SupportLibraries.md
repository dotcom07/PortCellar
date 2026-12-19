# Native Support and Media Library Notices

Every native macOS `.dylib` bundled in `lib/` and `lib/gst/` is inventoried with
its exact input SHA-256 and license family in `licenses/libraries.tsv`.

## License Families and Included Texts

| License family | Bundled libraries | License text in `licenses/` |
| --- | --- | --- |
| `LGPL-2.1-or-later` | Wine (`wine`, `wineserver`, `lib/wine/*`), DXMT (`winemetal.so`, `lib/dxmt/*`), `libgnutls.30.dylib`, `libtasn1.6.dylib`, `libiconv.2.dylib`, `libintl.8.dylib`, GLib (`libglib-2.0.0.dylib`, `libgio-2.0.0.dylib`, `libgmodule-2.0.0.dylib`, `libgobject-2.0.0.dylib`), GStreamer (`libgstreamer-1.0.0.dylib`, `libgst*.dylib`, and the 27 plugins in `lib/gst/gstreamer-1.0/`, including `applemedia` VideoToolbox and `libav` FFmpeg LGPL decoders), FFmpeg (`libavcodec`, `libavformat`, `libavfilter`, `libavutil`, `libswresample`, `libswscale`), `libmpg123.1.dylib` | `COPYING.LIB`, `GStreamer.txt`, `DXMT.txt` |
| `LGPL-3.0-or-later` | `libgmp.10.dylib`, `libnettle.8.dylib`, `libhogweed.6.dylib`, `libunistring.5.dylib`, `libidn2.0.dylib` | `LGPL-3.0.txt`, `GPL-3.0.txt` |
| `Apache-2.0` | `libMoltenVK.dylib` | `MoltenVK.txt` |
| `Apache-2.0 WITH LLVM-exception` | LLVM (statically linked inside DXMT `winemetal.so`) | `LLVM-Apache-2.0-Exception.txt` |
| `FTL` | `libfreetype.6.dylib` | `FreeType.txt` |
| `Libpng` | `libpng16.16.dylib` | `Libpng.txt` |
| `Zlib` | `libSDL2-2.0.0.dylib`, `libz.1.dylib`, DXVK-macOS (`lib/dxvk/*`) | `SDL2.txt`, `DXVK.txt` |
| `MPL-2.0 / LGPL-2.1-or-later` | Wine Gecko 2.47.4 (`share/wine/gecko/`) | `MPL-2.0.txt`, `WineGecko.txt`, `COPYING.LIB` |
| `MIT / GPL / LGPL (mixed)` | Wine Mono 10.4.1 (`share/wine/mono/`) | `WineMono.txt`, `COPYING.LIB` |
| `MIT` | `libbrotlidec.1.dylib`, `libbrotlienc.1.dylib`, `libbrotlicommon.1.dylib`, `libp11-kit.0.dylib`, `libffi.8.dylib`, `libffi.7.dylib`, `libMacportsLegacySupport.dylib` | MIT License (permission granted free of charge; copyright notices retained in upstream sources below) |
| `BSD` | `libbz2.1.0.dylib`, `libbz2.1.dylib`, `libzstd.1.dylib`, `libpcre2-8.0.dylib`, `liborc-0.4.0.dylib`, `libvpx.9.dylib`, `libvorbis.0.dylib`, `libvorbisenc.2.dylib`, `libogg.0.dylib`, `libtheoraenc.1.dylib`, `libtheoradec.1.dylib` | BSD-style licenses (retained in upstream sources below) |

## Corresponding Upstream Sources

- **Wine (LGPL WineCX 26.3.0 / Wine 11.0):**
  <https://media.codeweavers.com/pub/crossover/source/crossover-sources-26.3.0.tar.gz>
- **DXMT v0.81:**
  <https://github.com/3Shain/dxmt/tree/v0.81>
- **DXVK-macOS v1.10.3-20230507-repack:**
  <https://github.com/Gcenx/DXVK-macOS/releases/tag/v1.10.3-20230507-repack>
- **Wine Mono 10.4.1:**
  <https://github.com/wine-mono/wine-mono/releases/tag/wine-mono-10.4.1>
- **Wine Gecko 2.47.4:**
  <https://dl.winehq.org/wine/wine-gecko/2.47.4/>
- **GStreamer 1.28.1 and bundled media dependencies (`lib/gst/`):**
  Built by upstream GStreamer Cerbero 1.28.1:
  <https://gstreamer.freedesktop.org/pkg/src/1.28.1/cerbero-1.28.1.tar.gz>
  (SHA-256 `1825a64c035ca8b769d072160862736cc9650259e01a9137d79bc53fcbc58073`)
  and <https://gitlab.freedesktop.org/gstreamer/gstreamer/-/tags/1.28.1>.
- **Selected native support libraries (`lib/`, sourced from `Gcenx/macOS_Wine_builds` 11.0_1):**
  Build recipes and MacPorts port definitions live at
  <https://github.com/Gcenx/macOS_Wine_builds> and <https://github.com/macports/macports-ports>.
  Individual GNU/LGPL upstream source repositories:
  - GnuTLS: <https://www.gnutls.org/download.html>
  - GMP: <https://gmplib.org/>
  - Nettle / Hogweed: <https://www.lysator.liu.se/~nisse/nettle/>
  - libtasn1: <https://www.gnu.org/software/libtasn1/>
  - libunistring: <https://www.gnu.org/software/libunistring/>
  - libidn2: <https://www.gnu.org/software/libidn2/>
  - libiconv: <https://www.gnu.org/software/libiconv/>
  - gettext / libintl: <https://www.gnu.org/software/gettext/>
  - FreeType: <https://freetype.org/>
  - libpng: <https://www.libpng.org/pub/png/libpng.html>
  - SDL2: <https://www.libsdl.org/>
  - MoltenVK: <https://github.com/KhronosGroup/MoltenVK>
  - p11-kit: <https://p11-glue.github.io/p11-glue/p11-kit.html>
  - libffi: <https://sourceware.org/libffi/>
  - brotli: <https://github.com/google/brotli>
  - zstd: <https://github.com/facebook/zstd>
  - bzip2: <https://sourceware.org/bzip2/>
  - MacPorts legacy-support: <https://github.com/macports/macports-legacy-support>
