# Build Slime Feet for Nintendo Switch

These steps build `native/slimefeet.nro` on your own computer.

The repository does not include the game data. You need your own copy of the
PC version of Slime Feet.

## 1. Install the tools

You need:

- **devkitPro** with the Switch tools: devkitA64, libnx, deko3d, `uam` and
  `switch-tools` (this includes `elf2nro`).
- **Rust** with the `aarch64-unknown-none` target.
- **Python 3**.
- **Bash**. On Windows, use the devkitPro MSYS2 shell or WSL.

### devkitPro

Install devkitPro pacman from <https://devkitpro.org/wiki/Getting_Started>.

Then install the Switch tools:

```sh
sudo dkp-pacman -Syu
sudo dkp-pacman -S --needed switch-dev
```

On Windows, run the same `pacman` commands in the devkitPro MSYS2 shell,
without `sudo`.

The `switch-dev` group includes devkitA64, libnx, deko3d, `uam` and
`switch-tools`. If a package is missing, install it by name, for example
`sudo dkp-pacman -S uam`.

### Rust

Install Rust with [rustup](https://rustup.rs/), then add the target:

```sh
rustup target add aarch64-unknown-none
```

### Python

Install Python 3. The build needs no extra Python packages.

## 2. Get the source

```sh
git clone <repository-url> slime-feet-switch
cd slime-feet-switch
```

## 3. Build

Run this from the repository root. Point `--game` to your PC game folder
(the folder that contains `resources/app.asar`), or directly to `app.asar`
or an extracted `src` folder:

```sh
./build.sh --game /path/to/slime-feet-pc
```

If you already have a RomFS data folder, use `--romfs` instead:

```sh
./build.sh --romfs /path/to/romfs
```

The script checks that `DEVKITPRO` is set. If it is not set, it uses
`/opt/devkitpro`. To use a different location:

```sh
export DEVKITPRO=/path/to/devkitpro
```

If `./build.sh` is not executable, run `chmod +x build.sh` first.

You can limit the number of parallel build jobs with `--jobs N`.

### What the script does

1. Builds the Rust game core for `aarch64-unknown-none`.
2. Extracts the game data into `native/romfs/` with `tools/extract_game.py`,
   or copies your existing data there.
3. Compiles the shaders to `.dksh` with `uam`.
4. Builds the C++ shell with devkitA64 and packs the RomFS data.

The output is:

```
native/slimefeet.nro
```

The build needs `native/romfs/story.txt`. If it is missing, run the script
with `--game` or `--romfs`.

If the fonts `x68000_sans.ttf` or `consola.ttf` are missing, the script
continues with a warning, but text will not render.

### Optional icon

To add a custom icon, put a 256x256 JPEG file at `native/icon.jpg` before
the build.

## 4. Run on the Switch

Copy `native/slimefeet.nro` to `sdmc:/switch/` on your SD card. Open the
homebrew menu and start Slime Feet.
