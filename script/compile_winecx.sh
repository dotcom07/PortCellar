#!/bin/bash
set -eu
cd "$1"
base="$PWD"
lib="$base/support/lib"
gst="$base/media/GStreamer.framework/Versions/Current/lib"
opt="$(brew --prefix)/opt"
export PATH="$opt/bison/bin:$opt/flex/bin:$opt/llvm@21/bin:$opt/lld@21/bin:$opt/../bin:/usr/bin:/bin:/usr/sbin:/sbin"
export M4="$opt/m4/bin/m4"
export CC="/usr/bin/clang -arch x86_64" CXX="/usr/bin/clang++ -arch x86_64" MACOSX_DEPLOYMENT_TARGET=14.0
# Keep the build directory out of published binaries.
map="-ffile-prefix-map=$base=/winecx"
export CFLAGS="-O2 -g0 $map" CXXFLAGS="-O2 -g0 $map"
export LDFLAGS="-Wl,-headerpad_max_install_names -Wl,-rpath,@loader_path/../lib -Wl,-rpath,@loader_path/../.. -Wl,-rpath,@loader_path/../../gst -L$gst -L$lib"
export i386_CC=i686-w64-mingw32-gcc x86_64_CC=x86_64-w64-mingw32-gcc CROSSCFLAGS="-O2 -g0 $map"
export ac_cv_lib_soname_vulkan="" ac_cv_lib_soname_MoltenVK="@rpath/libMoltenVK.dylib"
export ac_cv_lib_soname_gnutls="@rpath/libgnutls.30.dylib" ac_cv_lib_soname_freetype="@rpath/libfreetype.6.dylib" ac_cv_lib_soname_SDL2="@rpath/libSDL2-2.0.0.dylib"
export PKG_CONFIG_LIBDIR=/dev/null
export GNUTLS_CFLAGS="-I$opt/gnutls/include" GNUTLS_LIBS=-lgnutls
export FREETYPE_CFLAGS="-I$opt/freetype/include/freetype2" FREETYPE_LIBS=-lfreetype
export SDL2_CFLAGS="-I$opt/sdl2/include/SDL2" SDL2_LIBS=-lSDL2
export GSTREAMER_CFLAGS="-I$opt/gstreamer/include/gstreamer-1.0 -I$opt/glib/include/glib-2.0 -I$opt/glib/lib/glib-2.0/include"
export GSTREAMER_LIBS="-lgstvideo-1.0 -lgstaudio-1.0 -lgsttag-1.0 -lgstbase-1.0 -lgstreamer-1.0 -lgobject-2.0 -lglib-2.0"
arch -x86_64 /usr/bin/true
mkdir obj
cd obj
ln -s "$gst/libfreetype.6.dylib" libfreetype.6.dylib
printf '#ifndef __x86_64__\n#error Wrong host architecture\n#endif\n' | $CC -x c -fsyntax-only -
for pair in "i686-w64-mingw32-gcc:80386" "x86_64-w64-mingw32-gcc:amd64"; do
    cc="${pair%%:*}"
    machine="${pair##*:}"
    "$cc" -c -x c /dev/null -o probe.o
    file probe.o | grep "Intel $machine COFF"
done
for dylib in "$lib"/{libMoltenVK,libgnutls.30,libfreetype.6,libSDL2-2.0.0}.dylib "$gst/libgstreamer-1.0.0.dylib"; do
    lipo "$dylib" -verify_arch x86_64
done

# Build LGPL vkd3d 1.18 (from verified sources/vkd3d) as 64-bit and 32-bit Windows PE DLLs
# so Wine links wined3d/d3d12/d3dcompiler against shared libvkd3d-1.dll, libvkd3d-shader-1.dll,
# and libvkd3d-utils-1.dll with zero external MinGW runtime DLL dependencies.
jobs="${JOBS:-$(sysctl -n hw.ncpu 2>/dev/null || echo 8)}"
mkdir -p "$base/vkd3d-perl5"
cat > "$base/vkd3d-perl5/JSON.pm" <<'PERLEOF'
package JSON;
use strict;
use warnings;
use JSON::PP ();
our @ISA = qw(JSON::PP);
sub import {
    shift;
    JSON::PP->export_to_level(1, 'JSON', @_);
}
1;
PERLEOF
(
    cd "$base/sources/vkd3d"
    autoreconf -fiv > "$base/vkd3d-autoreconf.log" 2>&1 || { tail -30 "$base/vkd3d-autoreconf.log"; exit 1; }
)
for target_arch in "x86_64-w64-mingw32:x86_64" "i686-w64-mingw32:i386"; do
    host="${target_arch%%:*}"
    arch="${target_arch##*:}"
    mkdir -p "$base/vkd3d-build-$arch"
    (
        cd "$base/vkd3d-build-$arch"
        env -u CC -u CXX -u CFLAGS -u CXXFLAGS -u LDFLAGS -u PKG_CONFIG_LIBDIR \
            PATH="$PATH" \
            PERL="/usr/bin/perl" \
            PERL5LIB="$base/vkd3d-perl5" \
            ac_cv_lib_soname_vulkan="" \
            ac_cv_lib_soname_vulkan_1="vulkan-1.dll" \
            "$base/sources/vkd3d/configure" \
                --host="$host" \
                --prefix="$base/vkd3d/$arch" \
                --disable-tests \
                --disable-demos \
                --disable-static \
                --enable-shared \
                --without-ncurses \
                --without-xcb \
                --without-opengl \
                --without-spirv-tools \
                WIDL=x86_64-w64-mingw32-widl \
                CPPFLAGS="-I$opt/vulkan-headers/include -I$opt/spirv-headers/include" \
                CFLAGS="-O2 -g0 $map" \
                LDFLAGS="-static-libgcc" \
                > "$base/vkd3d-configure-$arch.log" 2>&1 || { tail -30 "$base/vkd3d-configure-$arch.log"; exit 1; }
        env -u CC -u CXX -u CFLAGS -u CXXFLAGS -u LDFLAGS -u PKG_CONFIG_LIBDIR \
            PATH="$PATH" \
            PERL="/usr/bin/perl" \
            PERL5LIB="$base/vkd3d-perl5" \
            make -j"$jobs" > "$base/vkd3d-make-$arch.log" 2>&1 || { tail -30 "$base/vkd3d-make-$arch.log"; exit 1; }
        env -u CC -u CXX -u CFLAGS -u CXXFLAGS -u LDFLAGS -u PKG_CONFIG_LIBDIR \
            PATH="$PATH" \
            make install > "$base/vkd3d-install-$arch.log" 2>&1 || { tail -20 "$base/vkd3d-install-$arch.log"; exit 1; }
    )
done

export VKD3D_PE_CFLAGS="-I$base/vkd3d/x86_64/include/vkd3d"
export VKD3D_PE_LIBS="-lvkd3d-utils -lvkd3d -lvkd3d-shader"
export x86_64_LDFLAGS="-L$base/vkd3d/x86_64/lib"
export i386_LDFLAGS="-L$base/vkd3d/i386/lib"
export ac_cv_mingw_lib_vkd3d_utils=yes
export ac_cv_mingw_lib_vkd3d_shader=yes

if [ "$base/sources/wine/configure.ac" -nt "$base/sources/wine/configure" ]; then
    (cd "$base/sources/wine" && autoconf > "$base/wine-autoconf.log" 2>&1 || { tail -30 "$base/wine-autoconf.log"; exit 1; })
fi

/bin/bash "$base/sources/wine/configure" --build=x86_64-apple-darwin$(uname -r) --prefix=/opt/portcellar-wine --enable-archs=i386,x86_64 --disable-tests --without-x --without-dbus --without-sane --without-v4l2 --without-alsa --without-oss --without-pulse --without-cups --without-pcap --without-usb --without-gphoto --without-krb5 --without-inotify > ../configure.log 2>&1 || { tail -24 ../configure.log; exit 1; }
tail -20 ../configure.log
make -j"$jobs" > ../make.log 2>&1 || { grep -m12 -E 'error:|\*\*\*' ../make.log; exit 1; }
make install DESTDIR="$base/stage" > ../install.log 2>&1 || { tail -20 ../install.log; exit 1; }
mv "$base/stage/opt/portcellar-wine" "$base/install"
for arch_dir in "x86_64:x86_64-windows" "i386:i386-windows"; do
    arch="${arch_dir%%:*}"
    win_dir="${arch_dir##*:}"
    for dll in libvkd3d-1.dll libvkd3d-shader-1.dll libvkd3d-utils-1.dll; do
        cp -p "$base/vkd3d/$arch/bin/$dll" "$base/install/lib/wine/$win_dir/$dll"
        "$base/obj/tools/winebuild/winebuild" --builtin "$base/install/lib/wine/$win_dir/$dll"
    done
done
