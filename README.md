# Slime Feet Switch port

Source-only repository for the Nintendo Switch port of Slime Feet.
The game data (story, images, music, fonts) is NOT included.

## Layout

- `game/` — Rust game logic core (`aarch64-unknown-none` staticlib)
- `native/` — C++ libnx / deko3d shell, shaders, Makefile and linker script
- `third_party/` — single-header libraries (stb_image, stb_truetype, dr_mp3)
- `tools/` — scripts to extract game data from the PC release
- `build.sh` — builds `native/slimefeet.nro`

## Build

Requirements: devkitPro with devkitA64, libnx, deko3d and `uam`; Rust with the
`aarch64-unknown-none` target; Python 3.

```sh
# from a PC game folder (or app.asar)
./build.sh --game /path/to/slime-feet-pc

# or from an already extracted data folder
./build.sh --romfs /path/to/romfs
```

The output is `native/slimefeet.nro`. Copy it to `sdmc:/switch/` on the Switch
and run it from the homebrew menu. Game data must be placed in `romfs/` before
the build; `./build.sh --game ...` does this for you.
