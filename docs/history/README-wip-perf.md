# VIctory Scarlett WIP (`wip-perf`), state of 2026-11-28

A work-in-progress fork of the **Scarlett** branch of [VIctory](https://github.com/Marvisak/VIctory), the
Xbox Series high-level emulation layer, tuned for **NVIDIA cards on Windows**. It runs the Series X build of
the title about **3× faster** than the branch it started from on the same PC, and fixes the
`Failed to allocate upload buffer` crash that NVIDIA users hit a few minutes in.

> **This repository contains no game files, code or assets.** You need your own dump of the game (a folder
> with `game_scarlett_master.exe` in it). Don't open issues asking for game files.

Based on the `scarlett-fox` branch at `bc264a4` (its own README is kept as
[docs/README-scarlett-fox.md](docs/README-scarlett-fox.md); everything there still applies). Full lineage and
credits: [CREDITS.md](CREDITS.md).


> **Branch `oplite-wip`:** this work now sits on top of **OP-lite** (Op-lite's own continuation of
> the Scarlett branch, 2026-11-28: mimalloc and a fat-LTO build, faster guards, open lists, the
> 40-minute memory leak fix, texture rechecks, DLSS through Streamline, audio, keyboard and mouse).
> Its README is kept as [docs/README-oplite.md](docs/README-oplite.md). Build with
> `cargo build --profile diagfast -p victory --features diagnostics,mimalloc --locked`; DLSS with
> `.\scripts\play-scarlett.ps1 -Dlss quality -Streamline <Streamline 2.14 bin\x64>`.

---

## Quick start

First time? The full step-by-step guide (installing the tools, what each command does, switches,
measuring, updating, troubleshooting) is in **[docs/SETUP.md](docs/SETUP.md)**.

1. **Install once:** [Rust](https://rustup.rs) and the Visual Studio C++ build tools with a Windows SDK.
2. **Build** (PowerShell, in this folder):

   ```powershell
   cargo build --profile diag -p victory --features diagnostics --locked
   ```

3. **Run:**

   ```powershell
   .\scripts\play-scarlett.ps1 -Game 'D:\Games\YourDump'
   ```

   Or drag your game folder onto `Play-Scarlett.cmd`. The folder is remembered, so after that a double-click
   is enough.

The first start translates all shaders ahead (a console counts for a few minutes). It happens only once, and
again after a change to the shader translator. A rebuild that only touches `victory-gpu` keeps the cache.

Run it from a normal window, not as administrator.

## Measured

RTX 5070 Ti 16 GB, Ryzen 7 9800X3D, 32 GB, Windows 11, driver 610.47, diagnostics build, native 1440p
output, ray tracing off, hooks off. Measured standing on the dock after loading a save.

| | ms / frame | fps |
|---|---|---|
| `scarlett-fox` bc264a4 (when it didn't crash) | 120–130 | ~8 |
| + upload pool (no more address-space stalls) | ~45 | ~22 |
| + copy-back limit 256 KiB (copy-back 23 → 1 MB a frame) | ~36–37 | **26–27** |
| walking / driving | ~50 | ~20 |
| heavy inland scenes | ~48 | ~21 |

It's now GPU-bound (~92% load): the translated shaders at 1440p are the limit, not the layer.

## What was done, and why

### 1. The upload crash on NVIDIA: an address-space pool
**The problem.** The layer keeps its upload arenas and its "memory by address" directory inside the
[4 GiB, 2^37) range, so the card can address them with the title's own 37-bit pointers. On NVIDIA the
driver starts **CUDA inside every D3D12 process** (nvcuda64 comes in with NvPresent64 / nvppex / nvspcap64).
`cuInit` reserves ~36 GB + 20 GB (+8 GB) of that range, plus a 4 GB block at `0x1f00000000`. The title then
takes ~52 GB of its own (two 24 GB reservations), and the range is **full**.

From then on every upload's `VirtualAlloc2` fails with OS error 8. Each failed search walks the whole range
under the kernel's address-space lock, which stalls title threads (hence 120 ms frames). Eventually an
upload gets nothing back and the game dies with `D3D12 XDXR Error: Failed to allocate upload buffer`. This is
why the same exe "works for everyone on the forums" but not on some PCs: it depends on what the driver
reserves on that machine.

**The fix** (`crates/victory-gpu/src/upload.rs`):
- **Upload pool.** 4096 MB of address space reserved top-down early, stepping down to 2048 / 1024 / 512 if it
  doesn't fit. Uploads commit 64 KiB blocks from it. Set the size with `VICTORY_UPLOAD_POOL_MB` (`0` turns it off).
- **Failure cache.** A failed search is not retried for 5 s, so no more lock storms.
- **Heap fallback.** If both of those fail, the upload goes to process memory instead of returning null, so
  the game keeps going (with a rate-limited warning).
- **Ordering matters.** In builds with Streamline / DLSS the pool must be reserved **after** Streamline has
  the device. Taking CUDA's 4 GB slot first crashes CUDA (`0xc0000005` in nvcuda64), Streamline fails and the
  scene goes black. This branch has no DLSS, so it reserves the pool before the host device.

### 2. Copy-back limit (from clankenjoyer/scarlet-fps)
Shader writes to big ranges were copied back into title memory every frame (~23 MB a frame).
`VICTORY_GPU_BACK_MAX_KB=256` skips ranges over 256 KiB: copy-back drops to ~1 MB, 45 → 36 ms.
`-BackMaxKB -1` copies everything back, as before.

### 3. Writes beside the guards (on by default)
`VICTORY_COPY_BESIDE=1` / `VICTORY_STORE_BESIDE=1`: title writes next to a write guard no longer open the
whole guarded block. Guard-lock waits went from 38 to 8 ms a frame.

### 4. Water light programs left out
The two water light shaders (`5dc3b25986622949`, `6f225b641c5b0708`) put dark slabs on the water on NVIDIA.
They're skipped through `VICTORY_SKIP_PIPELINES`, which now works in every build, not only diagnostics.
This is a **workaround**: the water turns flat steel-blue. The real fix is in other forks (see Known problems).

### 5. Port constants (from Yaekai, opt-in)
`VICTORY_PORT_CONSTANTS=1` lets the card use the title's 32-bit graphics heap in place. It's slower on this
PC (150 ms a frame, the card reads it over the bus), so it's off by default. `-PortConstants` turns it on.

### 6. Diagnostics
- `VICTORY_RANGE_MAPS=1`: logs a map of [4 GiB, 2^37), with the loaded modules, at key moments (first upload,
  before/after the host device). The map at a failed search is always logged. Off by default, because module
  paths include your user folder.
- `VICTORY_PROBE_CUDA=1`: starts CUDA on its own before the host device, with maps around it, to see exactly
  what the driver takes.
- `scripts/measure.ps1`: a measured run. Everything the layer prints goes to `runs\measure-<date>-<time>.log`.

## Launcher switches (`scripts/play-scarlett.ps1`)

On by default: upload pool, writes beside guards, copy-back limit 256 KiB, water programs skipped.

| Switch | What it does |
|---|---|
| `-Game <folder>` | your dump (remembered) |
| `-Build diag\|release` | which build to run (diag is the measured one) |
| `-NoBeside` | turn off writes beside guards |
| `-BackMaxKB n` | copy-back limit in KiB, `-1` = off |
| `-NoWaterFix` | draw the two water light programs again |
| `-RefreshEach` | refresh host copies at each use (picture fix for stretched meshes; may cost time) |
| `-PortConstants` | Yaekai's in-place graphics heap (slower here) |
| `-Hooks` | memory hooks: ~10–15 ms faster, a few small textures can show old contents briefly |
| `-RayTracing` | the title's own ray tracing (much slower) |
| `-AutoStart` | press through the start screens |
| `-Extra "A=1;B=2"` | any environment settings, applied last |

The launcher prints a `Switches:` line at start so logs show what a run used.

## Known problems

- **Water:** flat steel-blue with the workaround; dark slabs without it. The proper fix runs the 64-lane
  programs correctly on 32-lane waves, with a tile slot per lane (fxceless/victory-fork `cd93552`,
  trustno1's VIctory-NVIDIA `64d4931`). It isn't ported here yet.
- **Blocky black-and-white shading** on dock planks and boat decks.
- **Black sun disc** in some skies.
- **No DLSS / frame generation** in this branch. If it's added, the upload pool must move after
  Streamline gets the device (see 1).
- **GPU-bound** around 26 fps at 1440p. The title's Series X path outputs 4K, so this branch patches it to
  native 1440p; 1080p (Series S mode) is lighter.
- **Recording / overlays:** NVIDIA's capture only records the desktop, not the game window.
- **First session stutters** while the driver builds its own pipeline cache. Later sessions are smoother.

## Where things are

| | |
|---|---|
| `crates/victory-gpu/src/upload.rs` | upload pool, failure cache, heap fallback, range maps, CUDA probe |
| `crates/victory-gpu/src/host.rs` | pool/map calls around device creation, copy-back limit |
| `crates/victory-hle/src/modules/xmem.rs` | pool reserved before the title's first big reservation |
| `crates/victory-gpu/src/port.rs`, `inplace.rs` | Yaekai's port constants |
| `crates/victory-gpu/src/pipeline.rs`, `draw.rs` | pipeline skip in every build |
| `scripts/play-scarlett.ps1`, `scripts/measure.ps1` | launcher and measured runs |

Commits on top of `bc264a4` say where each change comes from (`git log bc264a4..`).

## Credits

This is other people's work with a little on top. See **[CREDITS.md](CREDITS.md)**: Marvisak and the VIctory
contributors, fxceless, avatarmanz, codec-d, the Scarlett branch authors, Yaekai, clankenjoyer, and everyone
the upstream credits name. This branch's changes were made with [Claude Code](https://claude.com/claude-code).

## License

GPL-3.0-or-later, as VIctory. See [LICENSE](LICENSE).
