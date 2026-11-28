# HotScarlett in detail

The [README](../README.md) is enough to play. This page is for when something goes wrong, for testers, and for
the curious.

## What a start does

`Play-HotScarlett.cmd` runs `scripts\hotscarlett.ps1`, which does these steps in order:

1. **Settings.** It reads `settings.txt`. On the first start, it copies `settings.example.txt` to make it.
2. **Game folder.** If `game =` is empty, it shows a folder picker and saves your choice.
3. **Build.** It runs
   `cargo build --profile diagfast -p victory --features diagnostics,mimalloc --locked`.
   - Cargo rebuilds only what changed. With nothing changed, this takes a second or two.
   - The first build also downloads the exact Rust version pinned in `rust-toolchain.toml`.
   - The result is `target\diagfast\hotscarlett.exe`.
4. **Shaders ahead.** On the first start, after a new build, and after switching ray tracing, it translates
   every shader in `shaders.rpf` before the game opens: a few minutes. They're kept in the cache, so later
   starts skip this.
5. **Graphics prepared.** It builds every pipeline the game uses (a shader with its render settings, compiled
   by your graphics driver) before the game starts, in separate processes. A driver compiler that crashes then
   costs one pipeline, not the game. Two parts:
   - **The first start only:** the game boots once with `VICTORY_PREPARE=1`. It creates its ~84,000
     pipelines within about a minute; HotScarlett writes them down (`<cache>\pipelines\known-pipelines.bin`)
     and closes the game when no new one has come for 20 seconds.
   - **Every start:** `hotscarlett warm` builds what isn't built for this driver and this HotScarlett yet.
     This takes 10–30 minutes the first time and after a driver update, and a second otherwise.
     Pipelines first met while playing are recorded and built at the next start.
6. **Game settings.** It sets the game's saved screen and interface size to the output size (3840×2160, or
   1920×1080 in Series S mode), so the interface fits. It saves the original once, as `settings.xml.bak`.
7. **Start.** It starts the game with the tuned settings for the layer.

## Where things are

| What | Where |
|---|---|
| The program | `target\diagfast\hotscarlett.exe` in the HotScarlett folder |
| Shader and pipeline cache | `%LOCALAPPDATA%\HotScarlett\cache`. Delete it only to force a full re-translation |
| Saves and the game's settings | `%LOCALAPPDATA%\victory\data` |
| Logs | `%LOCALAPPDATA%\victory\logs` |
| Your settings | `settings.txt` in the HotScarlett folder (not in git) |

## Builds

| Profile | Command | Use |
|---|---|---|
| `diagfast` (default) | `cargo build --profile diagfast -p victory --features diagnostics,mimalloc --locked` | Playing and testing. It's the fastest build (whole-program optimisation) and it has the panel and logs. |
| `diag` | `cargo build --profile diag -p victory --features diagnostics --locked` | Quicker to build while changing code. |
| `release` | `cargo build --release -p victory --features mimalloc --locked` | No panel and no logs. |

To start a particular build, use `Play-HotScarlett.cmd -Build diag`.

## Options for testing

Everything in `settings.txt` can also be given on the command line, and the command line wins. There are more
options for testing the layer, all listed at the top of `scripts\hotscarlett.ps1`. For example:

```powershell
.\Play-HotScarlett.cmd -SeriesS                    # one start in Series S mode
.\Play-HotScarlett.cmd -Dlss performance -Panel    # DLSS performance, panel on
.\Play-HotScarlett.cmd -Extra "VICTORY_TEX_RECHECK=0"   # any VICTORY_ setting
.\Play-HotScarlett.cmd -Bare                       # none of the tuned settings: an A/B test
.\Play-HotScarlett.cmd -NoBuild                    # use the exe as it is
```

## Measuring

```powershell
.\scripts\measure.ps1             # any hotscarlett.ps1 options can follow
```

It writes everything the layer prints into `runs\measure-<date>-<time>.log`. While it runs, the console window
stays empty. Play for about two minutes in one place, then close the game.

The log gets a frame line every 5 seconds: frames per second, milliseconds per frame, and where they went. To
compare two settings, run the same spot of the same save twice.

## Keyboard and mouse

By default, the keyboard acts as a controller (the README lists the keys). OP-lite's native keyboard and mouse
is also included: set `keys =` to a key file with lines like `KEY = INPUT_ACTION, ... | INPUT_MENU_ACTION, ...`.
The format is described in [history/README-oplite.md](history/README-oplite.md). It's experimental.

## Building from a clean PC, by hand

```powershell
winget install Git.Git
winget install Rustlang.Rustup
winget install Microsoft.VisualStudio.2022.BuildTools --override "--quiet --wait --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"
# new PowerShell window
git clone https://git.ctag-cf.com/hotdaduska/hotscarlett.git HotScarlett
cd HotScarlett
cargo build --profile diagfast -p victory --features diagnostics,mimalloc --locked
.\Play-HotScarlett.cmd
```

## Rules for contributors

- **Never commit game files**, or anything made from them: caches, logs, dumps or captures. The `.gitignore`
  and `cargo xtask policy` (also run by the pre-commit hook in `.githooks/`) guard this. See
  [asset-policy.md](asset-policy.md).
- A commit taken from another fork names its source commit and keeps its author.
