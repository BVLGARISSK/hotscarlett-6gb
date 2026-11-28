# Setup and usage, step by step

Everything below is typed in **PowerShell**, as a normal user (not administrator).

## 1. Install the tools (once)

| What | Why | Command |
|---|---|---|
| Git | to download this repository | `winget install Git.Git` |
| Rust (rustup) | the compiler; the exact version is pinned in `rust-toolchain.toml` and installed automatically on the first build | `winget install Rustlang.Rustup` |
| Visual Studio C++ Build Tools + Windows SDK | the linker and Windows headers Rust needs | see below |

```powershell
winget install Microsoft.VisualStudio.2022.BuildTools --override "--quiet --wait --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"
```

Close and reopen PowerShell after installing, so the new commands are found. Check with `git --version` and
`cargo --version`.

You also need an up-to-date NVIDIA driver and your **own dump** of the game (a folder with
`game_scarlett_master.exe`, `shaders.rpf` and so on).

## 2. Download the source

```powershell
cd $HOME\Desktop
git clone https://github.com/<owner>/<repo>.git victory-scarlett-wip
cd victory-scarlett-wip
```

## 3. Build

```powershell
cargo build --profile diag -p victory --features diagnostics --locked
```

- `--profile diag`: an optimized build that keeps debug info and the performance counters. All the numbers in
  the README are from this build, and it's the launcher's default.
- `-p victory`: build only the `victory.exe` app.
- `--features diagnostics`: turns on the frame and memory statistics in the log.
- `--locked`: use the exact dependency versions in `Cargo.lock`.

The first build downloads the toolchain and dependencies and takes several minutes. Later builds only
recompile what changed. The result is `target\diag\victory.exe`.

Optional, a slimmer build without the statistics:

```powershell
cargo build --release -p victory --locked
```

Run it with `-Build release` (see below).

## 4. First start

```powershell
.\scripts\play-scarlett.ps1 -Game 'D:\Games\YourDump'
```

This is what happens:
1. The game folder is saved in `game-folder.txt`, so later starts don't need `-Game`.
2. **Shaders are translated ahead.** A console window counts through all the game's shaders, which takes a
   few minutes. This happens only on the first start, after a change to the shader translator, or after
   `-RayTracing` / `-NoProbeRays` is switched.
3. The game starts. A `Switches:` line in the console shows the settings in use.

The first session stutters a little while the NVIDIA driver builds its own pipeline cache. The second
session is smoother.

Instead of PowerShell you can drag the game folder onto `Play-Scarlett.cmd` once, and double-click it after
that.

## 5. Everyday use

```powershell
.\scripts\play-scarlett.ps1                  # play with the defaults
.\scripts\play-scarlett.ps1 -AutoStart       # skip the start screens (new game, no save)
.\scripts\play-scarlett.ps1 -Hooks           # ~10-15 ms faster; small textures can flash old contents
.\scripts\play-scarlett.ps1 -Build release   # run the release build
```

Controls: an Xbox controller works. On the keyboard: W A S D move, I J K L camera, Enter = A,
Backspace = B, Z / C = triggers, Q / E = bumpers, arrows = D-pad, Esc = Menu, Tab = View.

## 6. Switches, in plain words

| Switch | Use it when |
|---|---|
| `-NoWaterFix` | you want the real water shaders back (dark slabs on NVIDIA) |
| `-BackMaxKB -1` | something looks wrong and you want to rule out the copy-back limit (slower) |
| `-BackMaxKB 1024` | try a looser limit |
| `-NoBeside` | rule out the writes-beside-guards change |
| `-RefreshEach` | meshes look stretched |
| `-PortConstants` | test Yaekai's in-place heap (slower on most PCs) |
| `-RayTracing` | the game's own ray tracing (much slower) |
| `-NoProbeRays` | the base's lighting (bushes and trees glow violet) |
| `-NoPrecompile` / `-OnlyPrecompile` | skip, or only run, the shader step |
| `-Cache <folder>` / `-Data <folder>` | caches or saves somewhere else |
| `-Extra "NAME=value;NAME=value"` | set any environment variables |

Useful `-Extra` settings:

| Setting | What it does |
|---|---|
| `VICTORY_UPLOAD_POOL_MB=2048` | a smaller upload pool (default 4096; `0` turns it off) |
| `VICTORY_RANGE_MAPS=1` | log the address-range map at key moments (logs contain your user folder) |
| `VICTORY_PROBE_CUDA=1` | start CUDA on its own first and log what it reserves |
| `VICTORY_LOG=warn` | a quieter log |

Example: `.\scripts\play-scarlett.ps1 -Extra "VICTORY_UPLOAD_POOL_MB=2048;VICTORY_LOG=warn"`

## 7. Measuring

```powershell
.\scripts\measure.ps1                  # baseline
.\scripts\measure.ps1 -BackMaxKB -1    # any play-scarlett.ps1 switches
```

The game window's console stays empty: everything goes to `runs\measure-<date>-<time>.log`. Play about two
minutes in one spot, then close the game. Every 5 seconds the log has a frame line (fps, ms per frame,
copies, copy-back) plus memory lines. Compare two logs to see whether a switch helps.

## 8. Updating

```powershell
git pull
cargo build --profile diag -p victory --features diagnostics --locked
.\scripts\play-scarlett.ps1
```

The shader cache is kept unless the shader translator changed, in which case the launcher re-translates by
itself.

## 9. Where things are kept

| What | Where |
|---|---|
| Shader and pipeline cache | `%LOCALAPPDATA%\victory-scarlett\cache` |
| Saves | `%LOCALAPPDATA%\victory-scarlett\data` |
| Game folder remembered | `game-folder.txt` in the repo folder (not committed) |
| Measured runs | `runs\` in the repo folder (not committed) |

To force the shaders to translate again, delete `scarlett-shaders-ahead.txt` in the cache folder. To start
clean, delete the whole cache folder.

## 10. Troubleshooting

| Symptom | Try |
|---|---|
| `No ...victory.exe. Build it first` | run the build command in step 3 |
| `linker link.exe not found` | the C++ Build Tools are missing; redo step 1 and reopen PowerShell |
| Scripts are blocked | `Set-ExecutionPolicy -Scope CurrentUser RemoteSigned`, or use `Play-Scarlett.cmd` |
| `Failed to allocate upload buffer` | shouldn't happen in this branch. Run with `-Extra "VICTORY_RANGE_MAPS=1"` and check the log for `upload pool` lines |
| Black world, but the menu and map render | a DLSS / Streamline build with the pool in the wrong order (not this branch); see README section 1 |
| Missing or wrong faces in the first session | the shaders weren't translated ahead; don't use `-NoPrecompile` |
| Very low fps | make sure the game runs on the NVIDIA card, not integrated graphics, and that you built `diag` or `release`, not a debug build |
| Water looks flat blue | expected (workaround); see Known problems in the README |
