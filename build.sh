#!/usr/bin/env bash
# Build the Slime Feet Switch port (.nro).
#
# Steps:
#   1. Build the Rust game core for aarch64-unknown-none (staticlib).
#   2. Compile the GLSL shaders to deko3d .dksh with `uam`.
#   3. Build the C++ libnx/deko3d shell with devkitA64 and link the Rust library.
#   4. Pack the RomFS data and produce native/slimefeet.nro.
#
# Usage:
#   ./build.sh [--romfs <dir>] [--game <pc-game-folder-or-asar>] [--jobs N]
#
# --game extracts game data into native/romfs with tools/extract_game.py.
# --romfs copies an existing data directory into native/romfs.
# Without either, an existing native/romfs is reused.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROMFS_SRC=""
GAME_SRC=""
JOBS="$(nproc 2>/dev/null || echo 4)"

while [ $# -gt 0 ]; do
    case "$1" in
        --romfs) ROMFS_SRC="$2"; shift 2 ;;
        --game) GAME_SRC="$2"; shift 2 ;;
        --jobs) JOBS="$2"; shift 2 ;;
        -h|--help) sed -n '2,20p' "$0"; exit 0 ;;
        *) echo "unknown argument: $1" >&2; exit 2 ;;
    esac
done

: "${DEVKITPRO:=/opt/devkitpro}"
export DEVKITPRO
export PATH="$PATH:$DEVKITPRO/tools/bin:$DEVKITPRO/devkitA64/bin"

if ! command -v aarch64-none-elf-g++ >/dev/null 2>&1; then
    echo "devkitA64 not found. Install devkitPro with the Switch toolchain." >&2
    exit 1
fi

# 1) Rust game core
echo "==> building Rust game core (aarch64-unknown-none)"
rustup target add aarch64-unknown-none >/dev/null 2>&1 || true
RUSTFLAGS="-C relocation-model=pic" cargo build --release --target aarch64-unknown-none --manifest-path "$ROOT/game/Cargo.toml"
RUST_LIB="$ROOT/game/target/aarch64-unknown-none/release/libslimefeet_game.a"
if [ ! -f "$RUST_LIB" ]; then
    echo "Rust staticlib not found at $RUST_LIB" >&2
    exit 1
fi

# 2) RomFS data
mkdir -p "$ROOT/native"
if [ -n "$GAME_SRC" ]; then
    echo "==> extracting game data into native/romfs"
    rm -rf "$ROOT/native/romfs"
    python3 "$ROOT/tools/extract_game.py" --game "$GAME_SRC" --out "$ROOT/native/romfs"
elif [ -n "$ROMFS_SRC" ]; then
    if [ "$(cd "$ROMFS_SRC" && pwd)" != "$ROOT/native/romfs" ]; then
        echo "==> copying romfs from $ROMFS_SRC"
        rm -rf "$ROOT/native/romfs"
        mkdir -p "$ROOT/native/romfs"
        cp -r "$ROMFS_SRC"/. "$ROOT/native/romfs/"
    fi
fi
if [ ! -f "$ROOT/native/romfs/story.txt" ]; then
    echo "native/romfs/story.txt is missing." >&2
    echo "Run with --game <pc-game-folder> or --romfs <data-dir>." >&2
    exit 1
fi
if [ ! -f "$ROOT/native/romfs/fonts/x68000_sans.ttf" ] || [ ! -f "$ROOT/native/romfs/fonts/consola.ttf" ]; then
    echo "warning: fonts missing under native/romfs/fonts (text will not render)" >&2
fi

# 3) Shaders
echo "==> compiling shaders"
SHADER_OUT="$ROOT/native/romfs/shaders"
mkdir -p "$SHADER_OUT"
uam -s vert -o "$SHADER_OUT/main_vsh.dksh" "$ROOT/native/shaders/main_vsh.glsl"
uam -s frag -o "$SHADER_OUT/main_fsh.dksh" "$ROOT/native/shaders/main_fsh.glsl"

# 4) C++ shell + link + romfs packing
# devkitPro's Makefiles do not support spaces in paths, so build in a
# temporary directory without spaces and copy the result back.
echo "==> building Switch shell"
BUILD_TMP="$(mktemp -d)"
trap 'rm -rf "$BUILD_TMP"' EXIT
cp "$ROOT/native/Makefile" "$ROOT/native/switch.ld" "$BUILD_TMP/"
sed "s|-T %:getenv(DEVKITPRO /libnx/switch.ld)|-T $BUILD_TMP/switch.ld|" "$DEVKITPRO/libnx/switch.specs" > "$BUILD_TMP/switch.specs"
cp -r "$ROOT/native/source" "$ROOT/native/include" "$BUILD_TMP/"
cp -r "$ROOT/native/romfs" "$BUILD_TMP/romfs_src"
mkdir -p "$BUILD_TMP/romfs"
cp -r "$BUILD_TMP/romfs_src"/. "$BUILD_TMP/romfs/"
rm -rf "$BUILD_TMP/romfs_src"
mkdir -p "$BUILD_TMP/third_party" "$BUILD_TMP/rustlib/lib"
cp "$ROOT"/third_party/*.h "$BUILD_TMP/third_party/"
cp "$RUST_LIB" "$BUILD_TMP/rustlib/lib/libslimefeet_game.a"
if [ -f "$ROOT/native/icon.jpg" ]; then cp "$ROOT/native/icon.jpg" "$BUILD_TMP/icon.jpg"; fi
make -C "$BUILD_TMP" -j"$JOBS" RUST_LIBDIR="$BUILD_TMP/rustlib" CFLAGS_EXTRA=""

if [ -f "$BUILD_TMP/slimefeet.nro" ]; then
    cp "$BUILD_TMP/slimefeet.nro" "$ROOT/native/slimefeet.nro"
else
    echo "build failed: slimefeet.nro not produced" >&2
    exit 1
fi

echo "==> done: $ROOT/native/slimefeet.nro"
