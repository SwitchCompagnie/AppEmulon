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
[![License](https://img.shields.io/badge/license-MIT%20%2B%20GPL--2.0-ff006a?style=for-the-badge)](#licenses)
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
Drag your files onto the launcher, then start any game with one click. Each one keeps its own saves.

</td>
</tr>
<tr>
<td>

**🖱️ Mouse, keyboard and controllers**<br>
Clicks become touches, the button on the left turns the phone, the arrow keys tilt it, and typing works in text fields.
A game controller tilts the phone and presses the spots you choose ([Controls](#controls)).

</td>
<td>

**🧩 Honest about limits**<br>
When a game needs something AppEmulon doesn't have yet, it stops and tells you exactly what.

</td>
</tr>
<tr>
<td>

**🔊 Graphics and sound**<br>
OpenGL ES 1, 2 and 3 games, Core Graphics drawing, music, sound effects and video.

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

Each game or app keeps its own save data. Everything AppEmulon stores lives in one folder:

| System | Folder |
| --- | --- |
| Windows | `%APPDATA%\AppEmulon` |
| macOS | `~/Library/Application Support/AppEmulon` |
| Linux | `~/.local/share/AppEmulon` |

## 🎛️ Controls

| On the phone | With mouse and keyboard | With a controller (Xbox, PlayStation, most USB/Bluetooth pads) |
| --- | --- | --- |
| Touch | Click and drag | A button you mapped (see below) |
| Tilt left/right | Left/right arrow keys | Left stick or d-pad, left/right |
| Tilt forward/back | | Left stick or d-pad, up/down |
| Drag a finger | | Right stick moves a cursor, hold RT (or click the right stick) to touch |
| Turn the phone | Button on the left or F2 | |

Plug in a controller at any time; a short message appears when it connects.
Buttons do nothing until you map them, and each game keeps its own mapping:

1. In the game window, press **F3**.
2. Press a controller button (or push the left stick), then click the spot on the screen it should touch.
   Right-click instead removes that button's mapping, **Esc** cancels.
3. Repeat for other buttons, then press **F3** again to play.

A mapped d-pad direction touches its spot instead of tilting. A mapped left stick becomes an on-screen
joystick: it moves a finger around the spot you clicked instead of tilting. Mappings are saved in
`controllers\<app id>.txt` inside the AppEmulon folder. Buttons are named after the Xbox layout
(A = Cross, B = Circle, X = Square, Y = Triangle on PlayStation pads).

## 💾 Save states

A save state freezes the whole running game and lets you jump back to that exact moment later.

| To… | In the game window, press |
| --- | --- |
| Save to slot 1 | **F5** |
| Load slot 1 | **F9** |
| Save to slot 1, 2, 3 or 4 | **Shift+F5**, **Shift+F6**, **Shift+F7**, **Shift+F8** |
| Load slot 1, 2, 3 or 4 | **Shift+F9**, **Shift+F10**, **Shift+F11**, **Shift+F12** |

A message at the top of the game confirms each save and load, or says why it could not be done.
States are stored in `states\<app id>\slotN.state` inside the AppEmulon folder.

How it works:

- **What is saved**: the emulated memory, every CPU and thread register, the memory allocator, the
  Objective-C runtime and the state of every emulated framework (UIKit, Foundation, Core Foundation,
  OpenGL ES, audio, timers, run loops…), plus a copy of the game's own files (`Documents`, `Library`,
  `tmp`), so files on disk always match the game's memory. The file is compressed and starts with
  the AppEmulon version and a fingerprint of the exact emulator build.
- **What is rebuilt on load**: AppEmulon starts a fresh machine, puts the saved files and memory back,
  then rebuilds what lives outside the emulator: OpenGL ES textures, buffers, renderbuffers,
  framebuffers, shaders and programs are read back from the GPU when saving and re-created under their
  original names in a new OpenGL context; sound restarts from the saved playback positions; open files
  and SQLite databases are reopened at the same place; network connections come back closed (the game
  sees a lost connection).
- **When saving waits**: the game is saved between two turns of its main loop, so a save happens a few
  milliseconds after the key press. A game stuck in a nested loop or a long loading step cannot be
  saved; the message says so.
- **What refuses to save**, with a message naming the reason: a running camera or microphone, a video
  being decoded, an open zlib stream, a CommonCrypto digest in progress, an SQLite query in the middle
  of its results, an in-memory SQLite database, 3D or integer textures, more than 512 MB of game files.
- **Compatibility**: a state only loads in the same AppEmulon build that made it, and only for the
  same game. Loading a state also puts the game's files back as they were when it was saved.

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

You need [Rust](https://rustup.rs), CMake and a C compiler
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
sudo apt install cmake ninja-build libasound2-dev libxkbcommon-dev libwayland-dev libx11-dev libxcursor-dev \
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

`appemulon run game.ipa` starts a game straight from a terminal. Add `--stats` to print performance figures
every few seconds, or `--trace` to log every system call the game makes. `--render-scale 2` (up to 4) renders the
game at two to four times its original resolution. `appemulon check game.ipa` lists what a
game needs that AppEmulon doesn't have yet. `appemulon run --help` lists all options.
To test controller support without a controller, `--pad connect,1 --pad a,3 --pad lx=-1,4` simulates a controller
connecting at 1 s, A pressed at 3 s and the left stick pushed left at 4 s (`--controls file.txt` picks the mapping file).
To test save states, `--state-save 1@30 --state-load 1@50 --shot 29:before.png --shot 52:after.png` saves slot 1
30 s after launch, loads it at 50 s and captures the game screen at those wall-clock times (`--state-dir DIR`
stores the states elsewhere).

**To investigate a game:** `cargo fast` then `target\fast\appemulon.exe diagnose <game>` (an `.ipa` path or a name
from `compat/games.toml`). One run of 60 emulated seconds (`--seconds`) prints a short report: whether it loaded,
crashed (with the guest backtrace and registers) or survived, the unimplemented functions and methods it actually
hit, the last 30 host calls, every thread and what it waits on, frames and fps, whether the screen is blank or
frozen over time and the alerts still open. Three screenshots and the full log go to `--out` (a temporary folder by
default). Exit code: 0 content on screen, 1 crash or load failure, 2 blank or frozen screen. Use it instead of
repeated `run --trace` / `--stats` runs.

**Turbo mode.** `run --turbo` runs the game as fast as the computer allows instead of in real time: every clock the
game can read (mach_absolute_time, gettimeofday, NSDate, CACurrentMediaTime, timers, display links, sleeps, timed
waits, audio playback) follows an emulated clock that skips the waiting, so a game that idles between frames runs
several times faster (Geometry Dash Lite and Bejeweled 2: 8-10x), while a game whose own code keeps the CPU busy runs
at about real speed. Network waits stay in real time. `--shot`, `--tap` and scan timeouts are in emulated seconds.
`diagnose`, `compat scan` and `compat run` use turbo by default (`--real-time` turns it off); the launcher and plain
`run` stay in real time.

**Implementing a system API: test it first, without a game.** `crates/appemulon-runtime/src/testbench.rs` builds a
real emulator machine with no app loaded. Write a `#[test]` next to your code with `Bench::new()`, call functions by
their exported name (`b.call_u32("_CFHTTPMessageCreateEmpty", &[0, 1])`), send messages (`b.msg`, `b.class_msg`)
and build or read guest memory, strings, data and dictionaries (`b.bytes`, `b.string`, `b.data_bytes`...), then run
`cargo test -p appemulon-runtime --lib <name>` (a few seconds after an edit). The tests in `frameworks/cf3.rs` are an
example. Use `appemulon compat scan --only <game>` only at the end, to check the game itself.

**Fast builds while working.** `cargo fast` builds `target\fast\appemulon.exe` with the `fast` profile (release
optimisations, incremental, many codegen units): after an edit it rebuilds in about 25 s instead of about 2 min for
`--release`, and the emulator runs at nearly the same speed, so use it for `run` and `compat scan --only`. On Windows
`.cargo/config.toml` links with `rust-lld`, which is faster than `link.exe`. Keep `cargo build --release` for the final
check and for releases.

**Compatibility scan: run it before every push.** [`compat/games.toml`](compat/games.toml) lists every tested game
with its score out of 10, its status, its `.ipa` file name, the frame to capture (`frames`), optional `taps` (same
syntax as `--tap`), `verified = true` when a person checked the score, and `missing`: what the game uses that
AppEmulon does not implement. [GAMES.md](GAMES.md) is generated from it. Both are kept up to date by one command:

```
appemulon compat scan                 # static analysis of every .ipa in Downloads + the reference games run (pre-push)
appemulon compat scan --run           # also runs new IPAs and those whose missing features changed since their last run
appemulon compat scan --run-all       # runs every game, the longest ones first
appemulon compat scan --static-only   # static analysis only, nothing is started
appemulon compat scan --only "temple run"
```

The scan reads each `.ipa` (name, bundle id, version, executable), skips identical copies, then analyses every
executable straight from the archive, in parallel (`--static-jobs`, all cores by default): FairPlay encryption,
architectures, the imports and methods AppEmulon does not implement (what `appemulon check` lists), the engine
(Unity Mono/IL2CPP, cocos2d, Marmalade, Gameloft, Unreal...), ad/analytics SDKs, online-only signals (login screens,
socket and game-server libraries) and the subsystems the game uses (GLES1/GLES2, OpenAL, Audio Queue/Unit, video,
StoreKit, networking...). A game that cannot load (encrypted, 64-bit only, missing classes) scores 0 without being
started. A game never run gets a predicted ceiling: 3 when nothing is missing, 2 when some features are not
implemented, 1 when core UIKit/Foundation/CoreFoundation/GL functions are missing. A game that already ran keeps its
runtime result (the source of truth for 1-3 and for regressions); the scan flags it when its missing-feature list
shrank (worth re-running) or grew (regression risk). The 10 games marked `reference = true` in `games.toml` are
run on every scan, so the default scan takes a few minutes; the scan prints how long `--run` would take. Games are
started as many at a time as the free memory allows (each one takes about 1.5 GB; `--jobs` sets the number),
`--timeout 60` seconds each, in a temporary folder that is deleted right after. It records
what the app imports or calls that AppEmulon lacks, crashes, frames and fps, alert boxes, and three screenshots
(at 25%, 60% and 97% of the run), and turns them into a score: 0 encrypted, 64-bit only, missing classes or a
crash before the first frame · 1 stops after drawing, or ends on an online/update alert · 2 blank, frozen or
unchanging screen · 3 the screen keeps changing until the end with no crash. It never gives more than 3; higher
scores come from a person (set the score and status by hand: the entry is then treated as verified). A verified
score is kept as long as the game still draws, does not crash and does not stay blank (score 1: still draws
something); otherwise the scan prints a **regression** (with the screenshot) and exits with 1, and `--accept` writes
the lower automatic score instead. New IPAs are added, missing ones stay listed (`--prune` removes them). The
report (`scan.md`, `scan.json`, `shots/`, `logs/`) goes to `--out` (a temporary folder by default) and the per-IPA
results (runtime observations and static analyses) are cached in `%LOCALAPPDATA%\AppEmulon\compat-cache.json`;
`--only` runs the picked games whatever the mode; `--dry-run` writes nothing
but the report. `appemulon compat games-md` regenerates only GAMES.md (`--check` fails if it is out of date).

**Compatibility runs.** For screenshot-by-screenshot comparisons between two builds:

```
appemulon compat run --out runs/base --ipa-dir D:\ipas --jobs 3
appemulon compat run --out runs/new --ipa-dir D:\ipas --jobs 3 --baseline runs/base
appemulon compat compare --baseline runs/base --current runs/new
```

`compat run` starts every game whose `.ipa` is in `--ipa-dir` (default: `Downloads` in your home folder), each
with a fresh save folder, and stops it a few seconds (`--settle`) after the screenshot frame, or after `--timeout`
seconds. It writes `report.md`, `report.json`, `shots/` and `logs/` to `--out`, with frames, fps and crash lines
taken from `--stats`. With `--baseline` (or `compat compare`) it lists the regressions: a game that now crashes or
no longer reaches its frame, a screenshot that changed too much (the screenshot is cut into a 24×24 grid and a
cell counts as changed when its average colour moves by more than `--shot-threshold`; more than
`--shot-tolerance` percent of changed cells is a regression, and a red diff image goes to `diffs/`), or a peak fps
drop above `--fps-tolerance` percent. Small animations stay under the defaults. It exits with 1 when
it finds a regression and 2 when the run itself fails. `--only <name>` and `--min-score <n>` pick games, and
`--keep-work` keeps the extracted apps (in `--work`, a temporary folder by default) for the next run.

The code is in `crates/`:

| Folder | What it does |
| --- | --- |
| `appemulon-macho` | Reads app files |
| `appemulon-cpu` | Runs the app's processor code |
| `appemulon-runtime` | Recreates the system libraries apps expect |
| `appemulon-host` | Window, graphics, sound and input on your PC |
| `appemulon` | The launcher and the `appemulon` command |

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
- **The programs you build** (`appemulon` and `appemulon-launcher`) include the [Unicorn](https://www.unicorn-engine.org)
  processor emulator, which is under the GNU General Public License version 2. A built copy of AppEmulon as a whole
  is therefore covered by the [GPL-2.0](third_party/unicorn-engine-sys/COPYING). If you share builds, share them
  with their source code and include `LICENSE`, `third_party/unicorn-engine-sys/COPYING` and the font licenses
  below.
- **Launcher fonts**: Inter, Orbitron and Space Mono, under the SIL Open Font License
  ([Inter](crates/appemulon/assets/OFL-Inter.txt), [Orbitron](crates/appemulon/assets/OFL-Orbitron.txt),
  [Space Mono](crates/appemulon/assets/OFL-SpaceMono.txt)).
- **Other libraries** (each under its own license, listed in `Cargo.lock`): SQLite (public domain), Symphonia
  (MPL-2.0), OpenH264 (BSD-2-Clause) and the usual Rust crates (MIT or Apache-2.0).
- **Video and audio formats**: AppEmulon decodes H.264 video with OpenH264, built from source. Cisco's H.264
  patent coverage only applies to the binaries Cisco itself distributes, so in some countries decoding H.264
  may require a patent license. On Windows, other video formats are decoded by the system's own Media Foundation.

---

<div align="center">

<img src="docs/logo-tile.png" alt="" width="48">

<sub>Made with care by <a href="https://switchcompagnie.eu">Switch Compagnie</a></sub>

</div>
