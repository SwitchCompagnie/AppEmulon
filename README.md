<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/logo.svg">
  <img src="docs/logo-tile.png" alt="AppEmulon logo" width="150">
</picture>

# AppEmulon

**Play classic iPhone games and use old iPhone apps on your computer.**

[![Latest release](https://img.shields.io/github/v/release/SwitchCompagnie/AppEmulon?style=for-the-badge&color=9a5fd6&label=release)](https://github.com/SwitchCompagnie/AppEmulon/releases)
[![Downloads](https://img.shields.io/github/downloads/SwitchCompagnie/AppEmulon/total?style=for-the-badge&color=c79bf2)](https://github.com/SwitchCompagnie/AppEmulon/releases)
[![Platform](https://img.shields.io/badge/platform-Windows%20%7C%20Linux%20%7C%20macOS-a97ff5?style=for-the-badge)](#what-you-need)
[![Apps](https://img.shields.io/badge/apps-iPhone%20OS%202%20to%20iOS%2010%20(32--bit)-d3b4f7?style=for-the-badge)](#what-you-need)
<br>
[![Made with Rust](https://img.shields.io/badge/made%20with-Rust-ce422b?style=for-the-badge&logo=rust&logoColor=white)](#building-it-yourself)
[![License](https://img.shields.io/badge/license-MIT-ff006a?style=for-the-badge)](#licenses)
[![Stars](https://img.shields.io/github/stars/SwitchCompagnie/AppEmulon?style=for-the-badge&color=f3ecff&labelColor=555)](https://github.com/SwitchCompagnie/AppEmulon/stargazers)
[![Last commit](https://img.shields.io/github/last-commit/SwitchCompagnie/AppEmulon?style=for-the-badge&color=9a5fd6)](https://github.com/SwitchCompagnie/AppEmulon/commits/main)

**[Download](https://github.com/SwitchCompagnie/AppEmulon/releases)** ·
**[Games that work](GAMES.md)** ·
**[Build it yourself](#building-it-yourself)** ·
**[Report a bug](../../issues)**

<br>

<img src="docs/launcher.png" alt="The AppEmulon launcher" width="760">

<sub>Made by <a href="https://switchcompagnie.eu">Switch Compagnie</a></sub>

</div>

---

AppEmulon is a free, open-source program that opens games and apps made for the first generations of iPhone
(the 32-bit era, iPhone OS 2 to iOS 10, roughly 2008–2017) and runs them in a window on your computer.
It works best with apps made for iPhone OS 2 to iOS 6: apps that need iOS 7 or later often open but use more
features AppEmulon doesn't have yet.
It is developed and tested on **Windows** and also runs on **Linux** (tested on Ubuntu 24.04). macOS builds are
made automatically but have not been tested on a Mac yet. Some video formats and PC cameras currently work on
Windows only; elsewhere AppEmulon says so when a game needs them.

> [!NOTE]
> **Early project.** A good number of games already work well, and many games and apps do not work yet.
> When something is missing, AppEmulon tells you instead of failing silently.

## ✨ Highlights

<table>
<tr>
<td width="50%">

**🎮 The original games**<br>
Opens the real `.ipa` files of 32-bit iPhone games and apps, as they were released.

</td>
<td width="50%">

**📚 A simple library**<br>
Drag your files onto the launcher, then start any game with one click. Each one keeps its own saves, and they
share a photo library: a folder you fill with your own pictures and videos.

</td>
</tr>
<tr>
<td>

**🖱️ Mouse, keyboard and controllers**<br>
Clicks become touches, the button on the left turns the phone, the arrow keys tilt it, and typing works in text fields.
A game controller tilts the phone and presses the spots you choose (press **F3** in the game window to map buttons).
Games made for iOS game controllers get the controller itself, with its buttons, sticks and triggers.

</td>
<td>

**🧩 Honest about limits**<br>
When a game needs something AppEmulon doesn't have yet, it stops and tells you exactly what.

</td>
</tr>
<tr>
<td>

**🔊 Graphics and sound**<br>
OpenGL ES 1, 2 and 3 games, Core Graphics drawing, music, sound effects, video, and web pages with JavaScript.

</td>
<td>

**🛡️ No Apple code**<br>
Everything an app expects from the phone is rewritten from scratch. Nothing is copied from Apple.

</td>
</tr>
</table>

## 🚀 Getting started

1. Download the latest version from the [Releases page](https://github.com/SwitchCompagnie/AppEmulon/releases)
   (or [build it yourself](#building-it-yourself)):
   - **Windows:** `AppEmulon-Setup-<version>.exe`, then run it.
   - **Linux:** `AppEmulon-<version>-x86_64.AppImage`, then make it executable (`chmod +x`) and run it.
   - **macOS (Apple Silicon):** `AppEmulon-<version>-macos-arm64.dmg`, then drag **AppEmulon** into Applications.
     The app is not signed: the first time, right-click it and choose **Open**, or run
     `xattr -dr com.apple.quarantine /Applications/AppEmulon.app`.
2. Open **AppEmulon**.
3. Drag an `.ipa` file onto the window, or click **+ Add apps**.
4. Click **▶ Launch**.

Your library remembers every game and app you add. The ones you opened last appear first.

## 💻 What you need

- A computer with a reasonably recent graphics card (OpenGL ES 3.0 support, which almost every PC has).
- `.ipa` files of games or apps **that you obtained legally**. AppEmulon does not download, buy or unlock anything,
  and it does not tell you where to find apps.
- The app must not be protected by App Store encryption. AppEmulon does not remove copy protection: if a file is
  protected, the launcher marks it as **Encrypted file** and does not open it.
- 64-bit-only apps (made for iOS 11 and later) are not supported.

## 🎮 Using the launcher

| To… | Do this |
| --- | --- |
| Add a game or app | Drag the file onto the window, or click **+ Add apps** |
| Start it | Click **▶ Launch**. It opens in its own window |
| Stop it | Close its window, or click **Stop** at the bottom of the launcher |
| See what went wrong | Click **Details** on its card |
| Find something | Type in the search box |
| Remove it from the list | Click **Remove** (your file is not deleted) |
| Back up a game's saves | **•••** → **Back up saves** writes its `Documents` and `Library` folders to a .zip |
| Put saves back | **•••** → **Restore saves** replaces those folders with a backup (game closed) |
| Play a game made for both iPhone and iPad as the other device | **•••** → **Play as** → **iPad** (the default) or **iPhone**. It takes effect at the next launch |
| Play in another language | **Settings** → **Device language**. Games that include it show it, as on a phone set to it |
| Change the time games see | **Settings** → **Time zone**. **Automatic** follows your computer; pick a city for a game with events in another country |
| Turn a game that opens sideways | Click the button on the left of its window. The game remembers it |
| Give games photos or videos | Put JPEG, PNG, MOV or MP4 files in the `Photos` folder of the AppEmulon folder below. Games see them in the camera roll, and the pictures they save land there too |

Each game or app keeps its own save data. Everything AppEmulon stores lives in one folder:

| System | Folder |
| --- | --- |
| Windows | `%APPDATA%\AppEmulon` |
| macOS | `~/Library/Application Support/AppEmulon` |
| Linux | `~/.local/share/AppEmulon` |

## 🧩 When a game or app does not work

AppEmulon is honest about what it can't do. If a game or app needs something AppEmulon hasn't built yet, it stops
and the launcher shows one of these labels on its card:

| Label | Meaning |
| --- | --- |
| **Not supported yet** | The game or app uses features AppEmulon doesn't have yet. **Details** lists them. |
| **Stopped** | It closed unexpectedly, which usually means a bug in AppEmulon. |
| **Encrypted file** | The file is protected and cannot be opened. |

In **Details**, **Copy report** puts a short summary on your clipboard. Pasting it into a
[bug report](../../issues) helps a lot: it tells us exactly what to build next.

## 🕹️ Games that work

Many games are already playable, including TETRIS, Paper Toss 2, Zuma's Revenge HD, Candy Crush Saga,
Minecraft – Pocket Edition, Bomberman Touch, Temple Run, Nyan Cat Adventure and Mega Run.
The full list, with the version tested and how far each game gets, is in **[GAMES.md](GAMES.md)**.

## 🛠️ Building it yourself

You need [Rust](https://rustup.rs) and a C++ compiler
(on Windows: Visual Studio 2022 with *Desktop development with C++*).

```
git clone https://github.com/SwitchCompagnie/AppEmulon.git
cd AppEmulon
cargo build --release
```

You get two programs in `target/release/`: `appemulon-launcher` (the window with your library) and `appemulon`
(the engine it uses). Keep them in the same folder.

On Linux (Ubuntu 24.04 or similar), install the build dependencies first:

```
sudo apt install build-essential pkg-config libasound2-dev libxkbcommon-dev libwayland-dev libx11-dev libxcursor-dev \
  libxrandr-dev libxi-dev libegl1-mesa-dev libgles2-mesa-dev libgtk-3-dev libdbus-1-dev libudev-dev
```

The game window uses OpenGL ES 3.0 through EGL (Mesa provides it on X11 and Wayland).

On macOS there is no native OpenGL ES, so the game window renders through
[ANGLE](https://chromium.googlesource.com/angle/angle) (OpenGL ES 3.0 on top of Metal). This keeps exactly the same
graphics code on every system instead of maintaining a second desktop-OpenGL path. `libEGL.dylib` and
`libGLESv2.dylib` from ANGLE must sit next to `appemulon`; the macOS release includes them, and a source build
can get them from [vcpkg](https://vcpkg.io) with `vcpkg install "angle[metal]:arm64-osx-dynamic"` (copy the
`.dylib` files from `installed/arm64-osx-dynamic/lib`; vcpkg names them `liblibEGL_angle.dylib` and `liblibGLESv2_angle.dylib`, which also work). Without them, `appemulon run` stops with a message saying
which library is missing. The macOS release is not signed (see Getting started).

Each `v*` release tag builds the Windows installer, the Linux AppImage and the macOS disk image with GitHub Actions
(`.github/workflows/build.yml`, scripts in `packaging/`) and attaches them to a draft release; the same build can also
be started by hand from the Actions tab.

To make the Windows installer, install [NSIS](https://nsis.sourceforge.io) and run
`makensis /DVERSION=<version> installer\appemulon.nsi` after building. The installer lands in `dist\`.

<details>
<summary><b>For developers</b></summary>

<br>

**Running a game from a terminal.** `appemulon run game.ipa` starts it; `appemulon run --help` lists every option.
The useful ones: `--stats` (performance figures every few seconds), `--trace` (every system call), `--render-scale 2`
(up to 4), `--photos DIR`, `--pad connect,1 --pad a,3` (a simulated controller), `--state-save 1@30 --state-load 1@50`
(save states) and `--shot 29:before.png`. `appemulon check game.ipa` lists what a game needs that AppEmulon lacks.

**Investigating a game.** `appemulon diagnose <game>` (an `.ipa` path or a name from `compat/games.toml`) runs it for
60 emulated seconds and prints one report: load errors, crashes with the guest backtrace, the unimplemented functions
it hit, the last host calls, every thread and what it waits on, fps, and whether the screen stays blank or frozen.
Screenshots and the full log go to `--out`. Exit code: 0 content on screen, 1 crash or load failure, 2 blank or frozen.

**Turbo mode.** `run --turbo` follows an emulated clock that skips idle time (timers, sleeps, display links, audio),
so a game that waits between frames runs several times faster; network waits stay real. `diagnose` and `compat` use it
by default (`--real-time` turns it off); the launcher and plain `run` run in real time.

**Testing a system API without a game.** `crates/appemulon-runtime/src/testbench.rs` builds a real machine with no
app loaded. Write a `#[test]` with `Bench::new()`, call exported functions (`b.call_u32("_CFHTTPMessageCreateEmpty",
&[0, 1])`) or send messages (`b.msg`, `b.class_msg`), then run `cargo test -p appemulon-runtime --lib <name>`. Tests
never start a game.

**Fast builds.** `cargo fast` builds `target/fast/appemulon` with release optimisations and incremental compilation:
about 25 s after an edit instead of about 2 min for `--release`, at nearly the same speed.

**Compatibility scan: run it before every push.** [`compat/games.toml`](compat/games.toml) lists every tested game
with its score out of 10, status, file name, optional `taps`, `verified = true` when a person checked it, and what it
uses that AppEmulon lacks. [GAMES.md](GAMES.md) is generated from it.

```
appemulon compat scan                 # static analysis of every .ipa + the 10 reference games
appemulon compat scan --run           # also runs new games and games whose missing features changed
appemulon compat scan --run-all       # runs every game
appemulon compat scan --static-only   # analyses the files only (a few seconds)
appemulon compat scan --only "temple run"
```

The static pass reads every executable straight from its archive, in parallel: encryption, architectures, missing
imports and methods, engine, SDKs, online-only signals and subsystems. Encrypted and 64-bit-only games score 0 there.

Games then run in turbo, at low priority, several at a time (as many as cores and free memory allow, `--jobs` to
override), with only the files they open extracted. Each run is as short as its known score allows:

- a game that last reached its menus (3) stops as soon as its screen changes after 8 emulated seconds, or at
  `--timeout` (60 s);
- any other known game runs `--quick` seconds (20) and is run again in full only if it scores lower than before;
- a new game runs in full.

A run scores 0 for a crash or nothing drawn, 1 when it stops after drawing or ends on an online/update alert, 2 for a
blank or unchanging screen, and 3 when the screen keeps changing with no crash, minus a point when it called things
AppEmulon lacks. Scores above 3 come from a person and are kept while the game still draws without crashing;
otherwise the scan reports a **regression** and exits with 1 (`--accept` writes the automatic score). The report
(`scan.md`, `scan.json`, `shots/`, `logs/`) goes to `--out`; results are cached in
`%LOCALAPPDATA%\AppEmulon\compat-cache.json`. `appemulon compat games-md` regenerates GAMES.md only.

`compat run --out runs/new --baseline runs/base` and `compat compare` compare two builds screenshot by screenshot and
list games that now crash, look different or lost fps.

| Folder | What it does |
| --- | --- |
| `crates/appemulon-macho` | Reads app files |
| `crates/appemulon-cpu` | Runs the app's ARMv7 code: a recompiler for x86-64 and ARM64, and an interpreter elsewhere |
| `crates/appemulon-runtime` | Recreates the system libraries apps expect |
| `crates/appemulon-host` | Window, graphics, sound and input on your PC |
| `crates/appemulon` | The launcher and the `appemulon` command |

Contributions are welcome. Two rules: code must work for every app (no fixes for one particular game), and
anything AppEmulon cannot do must stop with a clear message rather than pretend it worked.

</details>

## ⚖️ Legal

AppEmulon is an independent project. It is **not affiliated with, endorsed by or sponsored by Apple Inc. in any
way.** It contains no Apple software, firmware, fonts, libraries or code: everything an app expects from the
system is rewritten from scratch, and text is drawn with fonts already installed on your computer.

Apple, iPhone, iPod touch, iPad, iOS, App Store and Game Center are trademarks of Apple Inc., registered in the
U.S. and other countries. Other game and app names belong to their respective owners and appear here only to
describe compatibility.

> [!IMPORTANT]
> **Only use AppEmulon with games and apps you obtained legally.** AppEmulon does not bypass copy protection,
> does not run encrypted App Store files, and does not help you obtain apps.

### Licenses

- **AppEmulon's own source code** is under the [MIT license](LICENSE).
- **The programs you build** (`appemulon` and `appemulon-launcher`) contain that code and the libraries below. If you
  share builds, include `LICENSE` and the font licenses.
- **Launcher fonts**: Inter, Orbitron and Space Mono, under the SIL Open Font License
  ([Inter](crates/appemulon/assets/OFL-Inter.txt), [Orbitron](crates/appemulon/assets/OFL-Orbitron.txt),
  [Space Mono](crates/appemulon/assets/OFL-SpaceMono.txt)).
- **Other libraries** (each under its own license, listed in `Cargo.lock`): SQLite (public domain), Symphonia
  (MPL-2.0), OpenH264 (BSD-2-Clause), the Boa JavaScript engine (MIT or Unlicense) and the usual Rust crates (MIT or Apache-2.0).
- **Video and audio formats**: AppEmulon decodes H.264 video with OpenH264, built from source. Cisco's H.264
  patent coverage only applies to the binaries Cisco itself distributes, so in some countries decoding H.264
  may require a patent license. On Windows, other video formats are decoded by the system's own Media Foundation.

---

<div align="center">

<img src="docs/logo-tile.png" alt="" width="48">

<sub>Made with care by <a href="https://switchcompagnie.eu">Switch Compagnie</a></sub>

</div>
