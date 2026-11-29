# HotScarlett on a 6 GB laptop card

Notes and measurements from one laptop: **RTX 4050 Laptop 6 GB** (about 5.0 GB DXGI budget), i7-13620H,
32 GB RAM, Windows 11, 1920x1080 screen. Driver and game build as of 2026-11-29. Your numbers will differ.

## What this fork changes

- **DLSS in Series S mode.** Upstream HotScarlett refused DLSS outside Series X, because DLSS needs the
  title on its FidelityFX path and only the Series X image is patched onto it. In Series S mode the title is
  on that path already (its shipping FSR4, 1280x720 -> 1920x1080), so DLSS can take the upscale dispatch at
  the title's own sizes with no image patch (`apps/victory/src/run.rs`, `patch_1440p`). Use `-Dlss quality`:
  the scene size stays the title's 1280x720; the mode only tells DLSS the ratio (2/3).
- **Launcher job caps.** `shaders --jobs 6` and `warm --used --jobs 4` in `scripts/hotscarlett.ps1`: this
  laptop froze under sustained all-core load.

## How to start

`Play-HotScarlett-6GB.cmd` (set `game =` and `streamline =` in `settings.txt` first). It runs Series S + DLSS
with these memory settings:

| Switch | Value | Why |
|---|---|---|
| `VICTORY_TEXTURE_BUDGET_MB` | 768 | 512 left textures blurred or black; no budget let VRAM run over |
| `VICTORY_TEXTURE_ROOM_PERCENT` | 80 | |
| `VICTORY_CARD_BUFFERS_MB` | 1024 | 512 made the card read ~6 GB over PCIe (3.6 fps) |
| `VICTORY_CARD_WINDOWS_MB` | 128 | |
| `VICTORY_DYNAMIC_SLOTS` | 262144 | |

## Measured (about one minute each, scenes not controlled)

fps from the layer's per-second frame log; memory from Windows performance counters.

| Run | fps | VRAM (dedicated) | Shared GPU memory | Free RAM |
|---|---|---|---|---|
| Series S + DLSS, the launcher's standing set + the settings above | **11-13** (7-8 in a new area while pipelines compiled) | 5.5 GB | 7.9 GB | 4.4 GB |
| Same + memory trims (`HEAP_PACK=1`, `LIST_POOL_IDLE_S=10`, `WINDOW_UNMAP=1`, `WINDOW_KB=1024`, `WINDOW_TAILS=1`, `SEND_SPARE_MB=128`) | 8-9 | 3.3 GB | 6.9 GB | 8.4 GB |
| Same as the first, `-Bare` (none of the launcher's ~60 standing switches) | 6-7 (~110 ms/frame on the GPU) | 4.4 GB | 5.3 GB | 5.8 GB |

- DLSS loaded in every run (sl.interposer, sl.dlss, nvngx_dlss in the process).
- The memory trims did what they say (2 GB less VRAM, 4 GB more free RAM), but pushed data into shared memory
  the card reads over PCIe: fps dropped by about a third. On a 6 GB card, leave them off.
- The standing set (OP-lite's) more than halves the GPU time per frame here: keep it.
- With the standing set, about 36 ms of an ~80 ms frame is the CPU preparing data (copies of ~40 MB a frame).

For comparison, a closed "Scarlett+DLSS" build on the same laptop (Series S, DLSS performance, 1440 output)
ran at a median of about 18 fps in play. With nine more switches from OP-lite's set that it knows
(`ASYNC_SUBMIT=1`, `CARD_AWAKE=0`, `BAKE_TEXTURES_MS=10000`, `FILL_TITLE=1`, `LATE_WAIT_LISTS=1024`,
`PIPELINE_WAIT_MS=500`, `QUEUE_MARKS=1`, `WIDE_MERGE=1`, `WIDE_TEXTURES=1`) it ran at about 15-16 fps but
with 37 % fewer memory waits (26 % less time waiting): fewer stutters, lower average.

## What limits a 6 GB laptop

- **VRAM**: the texture pool fills the card to its budget; what does not fit goes to shared memory (system RAM
  read over PCIe), which is slow every frame.
- **System RAM**: the process holds 17-22 GB private. With VRAM overflow on top, 32 GB runs out, Windows pages,
  and frames stall for seconds (sound too). Close other programs; more RAM helps the stalls, not the average.
- **CPU**: per-frame preparation on the host is a large share of the frame on a laptop CPU.

---

## 繁體中文摘要

在 RTX 4050 Laptop 6GB、i7-13620H、32GB RAM 的筆電上測的結果。

- **這個分支改了什麼**：讓 Series S 模式也能開 DLSS（直接接手遊戲原本的 FSR4，720p 放大到 1080p），並把著色器翻譯和管線預熱的核心數限制在 6 和 4，避免筆電當機。
- **怎麼用**：先在 `settings.txt` 設定 `game =` 和 `streamline =`，再雙擊 `Play-HotScarlett-6GB.cmd`。
- **結果**：Series S + DLSS 約 11～13 fps。額外的省記憶體開關會讓 VRAM 和 RAM 變寬裕，但 fps 掉三成，6GB 卡不建議開。`-Bare`（關掉預設那組開關）只有 6～7 fps，預設那組要保留。
- **瓶頸**：VRAM 不夠會溢出到 RAM，RAM 被吃滿就換頁卡頓，另外筆電 CPU 每幀準備資料也佔了很大一部分。
