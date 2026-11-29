<div align="center">

# AppEmulon

**Play classic iPhone games and use old iPhone apps on your computer.**

![The AppEmulon launcher](docs/launcher.png)

<sub>Made by <a href="https://switchcompagnie.eu">Switch Compagnie</a></sub>

</div>

---

AppEmulon is a free, open-source program that opens games and apps made for the first generations of iPhone
(the 32-bit era, iPhone OS 2 to iOS 6, roughly 2008–2014) and runs them in a window on your computer.
It is developed and tested on **Windows**. It should also build on macOS and Linux, but those are untested and
video playback currently works on Windows only.

> **Early project.** A few games already work well. Many games and apps do not work yet.
> When something is missing, AppEmulon tells you instead of failing silently.

## Getting started

1. Download the latest Windows build from the [Releases page](https://github.com/SwitchCompagnie/AppEmulon/releases)
   and unzip it anywhere (or [build it yourself](#building-it-yourself)).
2. Open **AppEmulon** (`appemulon-launcher.exe`).
3. Drag an `.ipa` file onto the window, or click **+ Add apps**.
4. Click **▶ Launch**.

Your library remembers every game and app you add. The ones you opened last appear first.

## What you need

- A computer with a reasonably recent graphics card (OpenGL ES 3.0 support, which almost every PC has).
- `.ipa` files of games or apps **that you obtained legally**. AppEmulon does not download, buy or unlock anything,
  and it does not tell you where to find apps.
- The app must not be protected by App Store encryption. AppEmulon does not remove copy protection: if a file is
  protected, the launcher marks it as **Encrypted file** and does not open it.
- 64-bit-only apps (made for iOS 11 and later) are not supported.

## Using the launcher

| To… | Do this |
| --- | --- |
| Add a game or app | Drag the file onto the window, or click **+ Add apps** |
| Start it | Click **▶ Launch**. It opens in its own window |
| Stop it | Close its window, or click **Stop** at the bottom of the launcher |
| See what went wrong | Click **Details** on its card |
| Find something | Type in the search box |
| Remove it from the list | Click **Remove** (your file is not deleted) |

Each game or app keeps its own save data. Everything AppEmulon stores lives in one folder:

| System | Folder |
| --- | --- |
| Windows | `%APPDATA%\AppEmulon` |
| macOS | `~/Library/Application Support/AppEmulon` |
| Linux | `~/.local/share/AppEmulon` |

### Controls

| On the iPhone | In AppEmulon |
| --- | --- |
| Touch the screen | Click with the left mouse button |
| Turn the phone a quarter turn | Press **F2** (AppEmulon remembers it for each game) |
| The screen | The window (iPhone 4 size, 640×960) |

## When a game or app does not work

AppEmulon is honest about what it can't do. If a game or app needs something AppEmulon hasn't built yet, it stops
and the launcher shows one of these labels on its card:

- **Not supported yet**: the game or app uses features AppEmulon doesn't have yet. **Details** lists them.
- **Stopped**: it closed unexpectedly, which usually means a bug in AppEmulon.
- **Encrypted file**: the file is protected and cannot be opened.

In **Details**, **Copy report** puts a short summary on your clipboard. Pasting it into a
[bug report](../../issues) helps a lot: it tells us exactly what to build next.

## Games that work

Each game was tested with the version shown. Another version of the same game may behave differently, so use that one if you can.

| Game | Version tested | Status |
| --- | --- | --- |
| TETRIS | 1.1.10 | Plays smoothly |
| Paper Toss 2 | 1.2.2 | Plays smoothly |
| Zuma's Revenge HD (iPad) | 1.1 | Playable |
| Need for Speed Undercover | 1.2.5 | Playable |
| Bejeweled Blitz | 1.11.0 | Playable, a bit slow |
| Candy Crush Saga | 1.0 | Playable |
| Zombie Lane | 1.2.7 | Playable |
| Cartoon Wars | 1.0.3 | Playable |
| Minecraft – Pocket Edition | 0.1.2 | Creates a world and lets you walk around, slow for now |
| TRON: Legacy | 1.31 | Starts and reaches its menus |
| Jetpack Joyride | 1.6.2 | Reaches the title screen (first start takes about 25 seconds) |
| Cooking Mama | 2.0.0 | Reaches the title screen |
| Fast & Furious Adrenaline | 1.0.0 | Reaches the race selection |
| Cube Run II | 1.0 | Reaches the menu |
| Glow Hockey | 2.2.4 | Reaches the menu (press F2 to hold it upright) |
| Arkanoid | 1.0 | Reaches the title screen |

Online features such as leaderboards, ads and in-app purchases act as if the device had no internet connection.

## Building it yourself

You need [Rust](https://rustup.rs), CMake and a C compiler
(on Windows: Visual Studio 2022 with *Desktop development with C++*).

```
git clone https://github.com/SwitchCompagnie/AppEmulon.git
cd AppEmulon
cargo build --release
```

You get two programs in `target/release/`: `appemulon-launcher` (the window with your library) and `appemulon`
(the engine it uses). Keep them in the same folder.

<details>
<summary>For developers</summary>

`appemulon run game.ipa` starts a game straight from a terminal. Add `--stats` to print performance figures
every few seconds, or `--trace` to log every system call the game makes. `appemulon run --help` lists all options.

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

## Legal

AppEmulon is an independent project. It is **not affiliated with, endorsed by or sponsored by Apple Inc. in any
way.** It contains no Apple software, firmware, fonts, libraries or code: everything an app expects from the
system is rewritten from scratch, and text is drawn with fonts already installed on your computer.

Apple, iPhone, iPod touch, iPad, iOS, App Store and Game Center are trademarks of Apple Inc., registered in the
U.S. and other countries. Other game and app names belong to their respective owners and appear here only to
describe compatibility.

**Only use AppEmulon with games and apps you obtained legally.** AppEmulon does not bypass copy protection, does not
run encrypted App Store files, and does not help you obtain apps.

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

<div align="center">
<sub>Made with care by <a href="https://switchcompagnie.eu">Switch Compagnie</a></sub>
</div>
