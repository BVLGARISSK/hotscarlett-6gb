# HotScarlett

Play **your own Xbox Series dump of GTA VI** (Scarlett, 1.0.2.1) on a Windows PC.

HotScarlett is built on [VIctory](https://github.com/Marvisak/VIctory), the Xbox Series compatibility layer,
and the community forks that followed it (see [CREDITS.md](CREDITS.md)). It runs the game's own code on your
PC and translates its graphics to Direct3D 12.

> **No game files are included, and none will be shared.** You need your own dump: a folder with
> `game_scarlett_master.exe` and `shaders.rpf` in it.

> **This fork** adds DLSS in Series S mode and a launcher for 6 GB laptop cards, with measurements:
> [docs/LAPTOP-6GB.md](docs/LAPTOP-6GB.md). Upstream: [hotdaduska/hotscarlett](https://git.ctag-cf.com/hotdaduska/hotscarlett).

## Download

This fork: **Code → Download ZIP** on [github.com/BVLGARISSK/hotscarlett-6gb](https://github.com/BVLGARISSK/hotscarlett-6gb),
or clone it with git (see the quick start below). It holds only source code and scripts; the program is built on
your PC. There is no prebuilt download.

Upstream's zip (without this fork's changes) is on its
[Releases](https://git.ctag-cf.com/hotdaduska/hotscarlett/releases) page:

| Version | File | SHA-256 | VirusTotal |
|---|---|---|---|
| v0.1.0 | HotScarlett-v0.1.0.zip | `126829673cb48e4ea42af335761ad5f998dfdfdd626ef50639daca78f27f3ef0` | [scan](https://www.virustotal.com/gui/file/126829673cb48e4ea42af335761ad5f998dfdfdd626ef50639daca78f27f3ef0) |

To check that your download is the scanned file, run `Get-FileHash HotScarlett-v0.1.0.zip` in PowerShell and
compare it with the hash above. The zip holds only source code and scripts; the program is built on your PC.

## What you need

| | Minimum | Recommended |
|---|---|---|
| Windows | 10 or 11, 64-bit | 11 |
| Graphics card | DirectX 12, 6 GB (Series S mode, see [docs/LAPTOP-6GB.md](docs/LAPTOP-6GB.md)) | NVIDIA RTX, 12 GB or more |
| Memory | 16 GB (Series S mode); 32 GB with a 6 GB card | 32 GB |
| Processor | 6 cores | 8 cores, recent |
| Disk | 10 GB free for the build and shader cache | an SSD |

Tested mostly on NVIDIA RTX 40 and 50 cards. 6 GB: one RTX 4050 Laptop (Series S + DLSS, about 11-13 fps); that
card's own memory overflows into system RAM, so it needs 32 GB. AMD and Intel cards may work but are not tested
in this fork: reports are welcome.

## Quick start

1. **Install the tools, once.** In PowerShell:

   ```powershell
   winget install Git.Git
   winget install Rustlang.Rustup
   winget install Microsoft.VisualStudio.2022.BuildTools --override "--quiet --wait --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"
   ```

   Then close PowerShell and open a new one.

2. **Get HotScarlett:**

   ```powershell
   git clone https://github.com/BVLGARISSK/hotscarlett-6gb.git HotScarlett
   ```

3. **Double-click `Play-HotScarlett.cmd`** in the HotScarlett folder. The first time, it asks for your dump's
   folder. On a 6 GB card use `Play-HotScarlett-6GB.cmd` instead (set `game =` and `streamline =` in
   `settings.txt`; see [docs/LAPTOP-6GB.md](docs/LAPTOP-6GB.md)).

That's all. On the first start it asks how you want to start:

- **1, prepare all graphics now (recommended):** the first start takes a while, once (about 20–45 minutes in
  all), and the game runs smoothly from the first time you play;
- **2, start as soon as possible:** the game opens after the build and shader steps, but stutters while its
  graphics compile during the first sessions. What you met gets prepared before each next start.

The answer is saved as `prepare = yes` or `no` in `settings.txt`. With 1, the first start:

1. it **builds** HotScarlett (5–15 minutes);
2. it **translates the game's shaders** (a few minutes);
3. it **prepares the graphics**: the game opens, loads for about a minute and **closes by itself**, then all
   of its graphics pipelines are built (10–30 minutes, with a progress line). Don't close anything meanwhile.

Later starts skip all of that and go straight to the game. After a graphics driver update, or an update of
HotScarlett, step 3 runs again by itself, without opening the game.

> **NVIDIA cards:** set **Shader Cache Size** to **10 GB** or **Unlimited** (NVIDIA Control Panel →
> Manage 3D settings). The prepared graphics are kept in the driver's cache, and the default size can be
> too small to keep them all.

## Settings

The first start creates **`settings.txt`** in the HotScarlett folder. Open it with Notepad, change what you
want, save, and start again.

| Setting | Values | What it does |
|---|---|---|
| `game` | a folder | your dump (filled in for you on the first start) |
| `prepare` | `yes` or `no` | build all graphics before playing (asked on the first start, see above) |
| `console` | `x` or `s` | Series X: 3840×2160, best picture. Series S: 1920×1080, much lighter (6-8 GB cards, 16 GB RAM) |
| `dlss` | `off`, `quality`, `balanced`, `performance`, `dlaa` | NVIDIA RTX only, Series X mode. See [DLSS](#dlss) |
| `streamline` | a folder | where NVIDIA Streamline is (needed for DLSS) |
| `dlss_preset` | a letter, `K` by default | DLSS model; K is the newest |
| `ray_tracing` | `off` or `on` | the game's own ray tracing: better light, much slower |
| `keys` | `pad` | the keyboard acts as a controller (below) |
| `panel` | `off` or `on` | show the stats panel from the start (F3 toggles it anyway) |

## Controls

A controller (Xbox or any XInput pad) works as on the console. Without one, the keyboard acts as a pad:

| Keys | Pad |
|---|---|
| W A S D | left stick |
| I J K L | right stick |
| Enter / Backspace / X / Y | A / B / X / Y |
| Q / E | LB / RB |
| Z / C | LT / RT |
| F / H | left / right stick click |
| arrows | d-pad |
| Esc / Tab | Menu / View |
| **F3** | stats panel on/off |

## DLSS

DLSS makes the game smoother on NVIDIA RTX cards, with a picture as good as the console's or better.

1. Download **NVIDIA Streamline** (free) from
   [github.com/NVIDIA-RTX/Streamline/releases](https://github.com/NVIDIA-RTX/Streamline/releases) and unzip it
   anywhere.
2. In `settings.txt`, set `dlss = quality` and `streamline =` the unzipped `bin\x64` folder, for example
   `streamline = C:\Tools\streamline-sdk-v2.14.16\bin\x64`.

The output stays at 3840×2160, so the interface is laid out right. With `quality`, the game draws its scene at
2560×1440, just like a Series X does.

## The stats panel (F3)

Press **F3** in the game to show or hide it. **When you report a problem or a result, include a screenshot
with the panel on**: it holds everything we need.

```
HotScarlett 0.1.0 (a1b2c3d)  AMD RYZEN 7 9800X3D
RTX 5070 TI 16GB  DRV 610.47  SERIES X  RT OFF
3840X2160  DLSS QUALITY K < 2560X1440
FPS 41.2  1% LOW 33  FRAME 24.3 MS  LONGEST 48
SUBMIT 22.1 MS  GPU 23.0 MS  LIMIT GPU
DRAWS 3796  DROPPED 226  SHADERS LEFT 3
UP 31 MB  TEXTURES 41 MB  COPY BACK 3.2 MS
RAM 25.1 GB  VRAM 10.1/14.9 GB  SHARED 5.2
```

- **Lines 1–3:** the build, your PC, and the picture settings.
- **FPS, 1% LOW:** the average, and the frame rate of the slowest 1% of frames over the last ten seconds:
  lower means more stutter.
- **LIMIT:** what holds the frame rate back. `GPU`: the graphics card. `CPU (SUBMIT)`: HotScarlett's own
  graphics thread. `CPU (GAME)`: the game's threads.
- **SHADERS LEFT:** shaders still being made. Stutter while this shows is expected.
- **SHARED:** graphics memory spilled into system RAM. If it grows and the game slows down, use Series S mode.

## Problems

| Problem | What to do |
|---|---|
| "Rust is not installed" | Do step 1 of the quick start, then open a new window. |
| The build fails | Make sure the C++ build tools are installed (step 1). Update with `git pull`, and try again. |
| It compiles shaders at every start | Don't move or delete `%LOCALAPPDATA%\HotScarlett\cache`. Changing `ray_tracing` or updating HotScarlett makes it translate again, once. On NVIDIA, raise the driver's Shader Cache Size (see the quick start). |
| `COMPILING SHADERS` shows in the game | A place or setting met for the first time (DLSS, Series S). Its pipelines are recorded, and built before the next start. |
| Crash with "not enough memory resources" | Use `console = s`, and close other programs. 6-8 GB cards and 16 GB PCs need Series S mode. |
| Black or frozen window at first | Wait: the first start translates shaders. The window title shows progress. |
| The interface is too big | Start once with the default settings: the launcher sets the game's saved screen size to match. |
| Keyboard does nothing | Click into the game window first. Enter is A. |
| DLSS doesn't start | Check the `streamline` folder holds `sl.interposer.dll`. The panel says `DLSS FAILED` and the log says why. |

**Logs** are in `%LOCALAPPDATA%\victory\logs`. **Saves** are in `%LOCALAPPDATA%\victory\data`.

## Reporting

Please include:

1. a screenshot with the **F3 panel** on;
2. what you did, and what happened;
3. the newest log from `%LOCALAPPDATA%\victory\logs`, if it crashed.

## Updating

```powershell
cd HotScarlett
git pull
```

Then start as usual: it rebuilds what changed by itself.

## More

- [docs/SETUP.md](docs/SETUP.md): the setup in detail, every option, measuring, and how it all fits.
- [docs/findings.md](docs/findings.md): what was measured, and what is next.
- [docs/architecture.md](docs/architecture.md): how the layer works.
- [docs/history/](docs/history/): the READMEs of the forks this came from.

## License

GPL-3.0-or-later, like VIctory: see [LICENSE](LICENSE). If you share a build of HotScarlett, share its source
too. Credits: [CREDITS.md](CREDITS.md).
