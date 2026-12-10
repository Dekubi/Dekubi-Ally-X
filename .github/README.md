# Dekubi X

Xbox Series X|S compatibility layer for Windows, also known as Dekubi-Ally-X. It runs a title natively on your PC from
game files you own and supply. Written in Rust, licensed GPL-3.0-or-later, built on
[larp](https://github.com/larpcity/larp) and VIctory.

**No game files are included.** This project is not affiliated with or endorsed by Microsoft or any game developer or
publisher.

| | |
|---|---|
| **Download** | [Releases](https://github.com/Dekubi/Dekubi-Ally-X/releases) (take the `portable.zip`) |
| **Current source** | [`dekubi-larp/0.2.15`](https://github.com/Dekubi/Dekubi-Ally-X/tree/dekubi-larp/0.2.15) |
| **What changed** | [What's New](https://github.com/Dekubi/Dekubi-Ally-X/blob/dekubi-larp/0.2.15/WHATS_NEW.md) |
| **Credits** | [CREDITS.md](https://github.com/Dekubi/Dekubi-Ally-X/blob/main/CREDITS.md) |
| **Bugs** | [Issues](https://github.com/Dekubi/Dekubi-Ally-X/issues) |

## Status

Releases are pre-releases. Version 0.2.15 was played on an RTX 5060 8 GB at 1080p with the Series S profile, at about
29 fps in the world. Other PCs will differ.

## Features

- Launcher with pages for game, display, upscaling, HDR, mods and controls, and automatic updates
- DLSS, DLSS Ray Reconstruction and FSR upscaling, and several kinds of frame generation
- HDR10 output with RenoDX tone mapping
- Keyboard and mouse, Xbox and PlayStation controllers
- In-game settings and mod menu

DLSS needs an RTX card and NVIDIA's own files: run `Get NVIDIA DLSS.cmd` from the package once. FSR needs AMD's runtime
files, which the package does not include.

## Start playing

1. Download and extract the `portable.zip` from [Releases](https://github.com/Dekubi/Dekubi-Ally-X/releases).
2. Run `Dekubi X.exe` and choose the folder with your own unpacked game files.
3. Press Play. The first start prepares shaders and takes longer.

## Build from source

Needs Windows 10/11 x64, Rust, the Visual Studio C++ build tools and the Windows SDK.

```powershell
git clone -b dekubi-larp/0.2.15 https://github.com/Dekubi/Dekubi-Ally-X.git
cd Dekubi-Ally-X
cargo build --release -p larp
```

## Branches

| Branch | What it holds |
|---|---|
| `dekubi-larp/0.2.x` | One branch per release since 0.2.3, based on larp. The highest number is current. |
| `merge/0.1.38` | The older 0.1.x line |
| `main` | This page, the credits and the first project skeleton |

Setup, controls and troubleshooting guides inherited from larp are in
[`docs/`](https://github.com/Dekubi/Dekubi-Ally-X/tree/dekubi-larp/0.2.15/docs). They use larp's file names.

## Credits

Dekubi X stands on the work of larp, VIctory, Darner, DropItLikeItsHot, RenoDX and many other projects and people. AI
contributors: Claude, Gemini (Antigravity) and Ollama. The full list is in
[CREDITS.md](https://github.com/Dekubi/Dekubi-Ally-X/blob/main/CREDITS.md).

## License

[GPL-3.0-or-later](https://github.com/Dekubi/Dekubi-Ally-X/blob/main/LICENSE). Bundled components keep their own
licenses.
