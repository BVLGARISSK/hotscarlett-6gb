# Starts the title in Series X mode with this branch's current settings.
#
#   .\scripts\play-scarlett.ps1 -Game 'D:\Games\MyDump'
#
# -Game        your own dump: the folder with game_scarlett_master.exe (or that file itself).
#              Remembered in game-folder.txt next to the repository's README, so later starts need no -Game.
# -Build       diagfast (default when built: fat LTO, mimalloc), diag or release
# -Dlss mode   DLSS through NVIDIA Streamline: dlaa, quality, balanced or performance (needs -Streamline or
#              VICTORY_STREAMLINE_DIR: Streamline 2.14's bin\x64). The output stays the stock 3840x2160 (quality:
#              scene 2560x1440, as Series X), so the interface is laid out right
# -DlssOutput 1440  OP-lite's 2560x1440 output instead (cheaper, but HUD and tips come out 1.5 times too big)
# -NativeKeys f  OP-lite's native keyboard and mouse with the key file f (native-keys.txt: KEY = INPUT_ACTION, ...
#              | INPUT_MENU_ACTION, ...). Without it the keyboard is the stand-in pad (Enter = A, ...), as before
# -DlssPreset X  the DLSS model preset for every mode (K and later: the transformer models); default: the library's
# -KeepSettings  leave the title's saved screen size alone (by default it is set to the output size, below)
# -Streamline  the folder with sl.interposer.dll, sl.common.dll, sl.dlss.dll and nvngx_dlss.dll
# -Victory     another victory.exe than target\<Build>\victory.exe
# -Cache       shader and pipeline caches (default: %LOCALAPPDATA%\victory-scarlett-op\cache). A first run fills them
#              and is slow; faces can be missing in that first run and are right from the second.
# -Data        saves (default: %LOCALAPPDATA%\victory\data, the layer's own and measure.ps1's)
# -RayTracing  the title's own ray tracing (VICTORY_BVH_BUILDER=1): better light, much slower. Off by default.
# -Bare        none of the standing settings below: only the folders (an A/B test of all of them at once)
# -SeriesS     Series S mode (--console series-s): 1080p output, lighter on the card and memory
# -AutoStart   presses through the start screens by itself, for a fresh start with no save
# -NoProbeRays the base's picture with ray tracing off: bushes, trees and palms glow violet. By default the
#              title's light probes are activated and every ray misses, as with an empty ray-tracing
#              structure (no cost measured); the first start after a change of this re-translates shaders.
# -Hooks       with the memory hooks: faster, but they can show a few small textures with old contents for a
#              moment. Off by default until that is fixed.
# -NoPrecompile  skip the step below
# -OnlyPrecompile  do the step below and stop, without starting the game
# wip-perf (measured 2026-11-27 on an RTX 5070 Ti / 9800X3D, standing on the dock after loading a save:
# 120-130 ms a frame before, 36 ms after; the upload pool itself is in the build, VICTORY_UPLOAD_POOL_MB):
# -NoBeside      the title's writes next to the write guards open the guarded block, as before (on by default:
#                VICTORY_COPY_BESIDE=1, VICTORY_STORE_BESIDE=1; guard-lock waits 38 -> 8 ms a frame)
# -BackMaxKB n   shader writes to ranges over n KiB are not copied back into title memory (default 256: copy-back
#                23 -> 1 MB a frame, 45 -> 36 ms a frame; -1 copies everything back, as before)
# -NoWaterFix    the water's shader fixes off (VICTORY_WATER_TILE_SLOTS=0, VICTORY_THREAD_TICKET=0): the
#                water light's tile lists one slot a lane (fxceless cd93552) and console threads from a
#                group counter (trustno1 854f57f) are on by default; translated again after a change
# -SkipWaterLight  leave the two water light programs out (the old workaround: no dark slabs, but flat
#                steel-blue water; VICTORY_SKIP_PIPELINES)
# -RefreshEach   VICTORY_REFRESH_ONCE=0: host copies refreshed at each use, not once per list (picture fix for
#                stretched meshes in some forks; may cost time)
# -PortConstants VICTORY_PORT_CONSTANTS=1 (Yaekai): the title's 32-bit graphics heap used in place by the card
#                (measured slower here: the card reads it from system memory, 150 ms a frame)
# -Extra "NAME=value;NAME=value"  any settings, last word
# -More        other settings, last word: -More @{ VICTORY_LOG = 'warn' }
#
# Before the game starts, the game's shaders are translated ahead (victory.exe shaders <shaders.rpf>) whenever
# that is needed: on the first start, after a new build of victory.exe, and after a change of a setting that
# changes the translation (-RayTracing, -NoProbeRays). It takes a few minutes and is remembered in the cache
# folder, so later starts go straight to the game. Without it the first session translates while playing:
# slow, and faces can be drawn wrong for that session.
#
# Run it from a normal window, not as administrator.
param(
    [string]$Game = '',
    [ValidateSet('diagfast', 'diag', 'release')][string]$Build = 'diagfast',
    [ValidateSet('', 'dlaa', 'quality', 'balanced', 'performance')][string]$Dlss = '',
    [string]$Streamline = $env:VICTORY_STREAMLINE_DIR,
    [string]$NativeKeys = '',
    [switch]$KeepSettings,
    [ValidatePattern('^[A-Oa-o]?$')][string]$DlssPreset = '',
    [ValidateSet('4k', '1440')][string]$DlssOutput = '4k',
    [string]$Victory = '',
    [string]$Cache = '',
    [string]$Data = '',
    [switch]$RayTracing,
    [switch]$AutoStart,
    [switch]$SeriesS,
    [switch]$Bare,
    [switch]$NoProbeRays,
    [switch]$ProbeRays,
    [switch]$Hooks,
    [switch]$NoHooks,
    [switch]$NoPrecompile,
    [switch]$OnlyPrecompile,
    [switch]$RefreshEach,
    [switch]$NoBeside,
    [int]$BackMaxKB = 256,
    [switch]$NoWaterFix,
    [switch]$SkipWaterLight,
    [switch]$PortConstants,
    [string]$Extra = '',
    [hashtable]$More = @{}
)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$remembered = Join-Path $root 'game-folder.txt'

if (-not $Game -and (Test-Path -LiteralPath $remembered)) { $Game = (Get-Content -LiteralPath $remembered -TotalCount 1) }
if (-not $Game) { throw "Say where your dump is: .\scripts\play-scarlett.ps1 -Game 'D:\Games\MyDump'" }
$Game = $Game.Trim().Trim('"')
if ((Test-Path -LiteralPath $Game -PathType Leaf) -and $Game.EndsWith('.exe')) { $Game = Split-Path -Parent $Game }
$exe = Join-Path $Game 'game_scarlett_master.exe'
if (-not (Test-Path -LiteralPath $exe -PathType Leaf)) { throw "No game_scarlett_master.exe in $Game. -Game is the folder of your dump." }
Set-Content -LiteralPath $remembered -Value $Game -Encoding utf8

# Without -Build: the first of diagfast, diag and release that is built
if (-not $Victory -and -not $PSBoundParameters.ContainsKey('Build')) {
    $Build = @('diagfast', 'diag', 'release') | Where-Object { Test-Path -LiteralPath (Join-Path $root "target\$_\victory.exe") } | Select-Object -First 1
    if (-not $Build) { $Build = 'diagfast' }
}
if (-not $Victory) { $Victory = Join-Path $root "target\$Build\victory.exe" }
if (-not (Test-Path -LiteralPath $Victory -PathType Leaf)) {
    throw "No $Victory. Build it first: cargo build --profile diagfast -p victory --features diagnostics,mimalloc --locked"
}
if (-not $Cache) { $Cache = Join-Path $env:LOCALAPPDATA 'victory-scarlett-op\cache' }
if (-not $Data) { $Data = Join-Path $env:LOCALAPPDATA 'victory\data' }
New-Item -ItemType Directory -Force -Path $Cache, $Data | Out-Null

# Settings left in this window by an earlier start go: only what is below counts.
Get-ChildItem Env: | Where-Object { $_.Name -like 'VICTORY_*' } | ForEach-Object { Remove-Item "Env:$($_.Name)" }

$set = [ordered]@{
    VICTORY_GAME_DIR  = $Game
    VICTORY_CACHE_DIR = $Cache
    VICTORY_DATA_DIR  = $Data

    # OP-lite's best set (scripts/play-best.ps1 of 2026-11-28, RTX 4080 SUPER / 9800X3D), with its picture,
    # memory and speed fixes: faster guards, open lists, descriptor fills aside, the placed-view leak fix,
    # stale tables, texture rechecks, the 65,535-group split, water loops, the ambient stand-in, audio, input
    VICTORY_ASYNC_SUBMIT = '1'; VICTORY_BACK_OWN_VIEW = '1'; VICTORY_BAKE_DELTA = '1'; VICTORY_BAKE_TEXTURES_MS = '10000'
    VICTORY_BATCH_KEEP = '1'; VICTORY_CARD_AWAKE = '0'; VICTORY_CARD_BUFFERS_MIN_KB = '64'; VICTORY_CARD_FILLS_BATCH = '0'
    VICTORY_CARD_METER = '1'; VICTORY_CARD_REHASH_RUNS = '1'; VICTORY_CARD_STEPS = '2'; VICTORY_CONST_DEDUP = '1'
    VICTORY_COPY_PLAIN = '1'; VICTORY_CUT_TABLES = '1'; VICTORY_DSP_CONVOLVE = '1'; VICTORY_FILL_ASIDE = '1'
    VICTORY_FILL_TITLE = '1'; VICTORY_FRAME_LOG = '1'; VICTORY_GATHER_DISPATCH = '0'; VICTORY_GROUPS_SPLIT = '2'
    VICTORY_GUARDS_FAST = '1'; VICTORY_INDIRECT_BATCH = '2'; VICTORY_INDIRECT_GATHER = '1'; VICTORY_INDIRECT_WINDOW = '1'
    VICTORY_JOIN_COPIES = '1'; VICTORY_JOIN_PARTS = '8'; VICTORY_LATE_WAIT_LISTS = '1024'; VICTORY_LDS_FIRST_INIT = '1'
    VICTORY_LEVELS_ON_DEMAND = '0'; VICTORY_LISTS_OPEN = '1'; VICTORY_LIST_ALIAS_EXACT = '1'; VICTORY_LIST_HOLD = '1'
    VICTORY_LOOPS_WAVE = '1'; VICTORY_MAP_LOCK_FINE = '1'; VICTORY_MAP_THREADS = '1'; VICTORY_MIRROR_FAST = '1'
    VICTORY_OPUS_RESULT = '1'; VICTORY_OWNERLESS_VIEWS = '1048576'; VICTORY_PARTIAL_DELTA = '1'; VICTORY_PIPELINE_WAIT_MS = '500'
    VICTORY_PLACED_PAD_IGNORE = '1'; VICTORY_PLANE_NOW = '1'; VICTORY_POOL_CAP = '1'; VICTORY_POOL_DISCARD = '1'
    VICTORY_POOL_DISCARD_PIECE = '32'; VICTORY_QUEUE2 = '1'; VICTORY_QUEUE_MARKS = '1'; VICTORY_REFRESH_ONCE = '0'
    VICTORY_RELAY = '2'; VICTORY_RELAY_COPY = '1'; VICTORY_SAMPLERS_MADE = '1'; VICTORY_SECTION_PAGES = '256'
    VICTORY_SEND_SPARE_MB = '768'; VICTORY_SHOW_AFTER = '1'; VICTORY_SOFT_VIEWS = 'copies'; VICTORY_STAGING_PACK = '1'
    VICTORY_STAGING_REST_MS = '250'; VICTORY_TABLE_MEMO = '1'; VICTORY_TABLE_NAMED_ONLY = '1'; VICTORY_TEXTURE_NO_WAIT = '1'
    VICTORY_TEX_PASS_PREFETCH = '1'; VICTORY_UPLOAD_AHEAD = '1'; VICTORY_WAVE_PAIRS_FIRST = '1'; VICTORY_WIDE_BACK = '1'
    VICTORY_WIDE_MERGE = '1'; VICTORY_WIDE_TEXTURES = '1'; VICTORY_WORD_HASH = '1'; VICTORY_TEX_RECHECK = '1'
    VICTORY_AMBIENT = '0.8'; VICTORY_AMBIENT_AIR = '1.5'; VICTORY_AMBIENT_MOST = '2'
}
if ($Bare) {
    # (-Bare) only the folders: every standing setting above off
    foreach ($k in @($set.Keys)) { if ($k -notin 'VICTORY_GAME_DIR', 'VICTORY_CACHE_DIR', 'VICTORY_DATA_DIR') { $set.Remove($k) } }
}
if ($Hooks -and -not $NoHooks) {
    # The memory hooks
    $set.VICTORY_GPU_ONLY = '1'; $set.VICTORY_KNOWN_WRITES = '1'
}
if (-not $NoProbeRays -and -not $RayTracing) { $set.VICTORY_PROBE_RAYS = '1' }
if ($RayTracing) { $set.VICTORY_BVH_BUILDER = '1' }
if ($AutoStart) {
    $set.VICTORY_AUTO_INPUT = 'd>=15,rep(A,1,d<10),w3,d>=20,w1,rep(A,1,d>=35),w1.5,Down,w7,Down,w0.6,A,w1.5,A,w0.7,Down,w0.5,A,w0.7,Down,w0.5,A'
}
$tests = @()
if ($NativeKeys) {
    if (-not (Test-Path -LiteralPath $NativeKeys)) { throw "-NativeKeys: no file $NativeKeys" }
    $set.VICTORY_KEYBOARD_EVENTS = '1'; $set.VICTORY_NATIVE_INPUT = '1'; $set.VICTORY_NATIVE_KEYS = (Resolve-Path -LiteralPath $NativeKeys).Path
    $tests += 'NativeKeys'
}
if ($Dlss) {
    if (-not $Streamline -or -not (Test-Path -LiteralPath (Join-Path $Streamline 'sl.interposer.dll'))) {
        throw "-Dlss needs -Streamline <folder with sl.interposer.dll> (NVIDIA Streamline 2.14, bin\x64)"
    }
    $set.VICTORY_DLSS = $Dlss; $set.VICTORY_STREAMLINE_DIR = $Streamline; $tests += "DLSS=$Dlss"
    if ($DlssOutput -eq '4k') { $set.VICTORY_DLSS_OUTPUT = '4k'; $tests += 'output 4K' } else { $tests += 'output 1440p' }
    if ($DlssPreset) { $set.VICTORY_DLSS_PRESET = $DlssPreset.ToUpper(); $tests += "preset $($DlssPreset.ToUpper())" }
}
if ($Bare) { $tests += 'Bare' }
if ($RefreshEach) { $set.VICTORY_REFRESH_ONCE = '0'; $tests += 'RefreshEach' }
if (-not $NoBeside) { $set.VICTORY_COPY_BESIDE = '1'; $set.VICTORY_STORE_BESIDE = '1'; $tests += 'Beside' }
if ($BackMaxKB -ge 0) { $set.VICTORY_GPU_BACK_MAX_KB = [string]$BackMaxKB; $tests += "BackMaxKB=$BackMaxKB" }
if ($NoWaterFix) { $set.VICTORY_WATER_TILE_SLOTS = '0'; $set.VICTORY_THREAD_TICKET = '0'; $tests += 'NoWaterFix' }
if ($SkipWaterLight) { $set.VICTORY_SKIP_PIPELINES = '5dc3b25986622949,6f225b641c5b0708'; $tests += 'SkipWaterLight' }
if ($PortConstants) { $set.VICTORY_PORT_CONSTANTS = '1'; $tests += 'PortConstants' }
# (from clankenjoyer/scarlet-fps 0009547) The title lays its interface out for the screen size saved in its
# settings (settings.xml, resolutionFullscreen), not for the size it draws: saved at 4K by a Series X run, the
# interface came out 1.5 times too big at DLSS's 2560x1440. That saved size is set to the output size (2560x1440
# with DLSS, 1920x1080 in Series S mode, else 3840x2160), and its interface size (uiResolution) too; the file
# is kept once as settings.xml.bak.
if (-not $KeepSettings) {
    $want = if ($Dlss -and $DlssOutput -eq '1440') { '2560x1440' } elseif ($SeriesS) { '1920x1080' } else { '3840x2160' }
    $w, $h = $want -split 'x'
    foreach ($titleDir in @(Get-ChildItem -LiteralPath $Data -Directory -ErrorAction SilentlyContinue)) {
        $xml = Join-Path $titleDir.FullName 'storage\settings\settings.xml'
        if (-not (Test-Path -LiteralPath $xml)) { continue }
        try {
            $text = [System.IO.File]::ReadAllText($xml)
            # The screen size and the interface's size (uiResolution), both
            $new = $text
            foreach ($tag in 'resolutionFullscreen', 'uiResolution') {
                $re = [regex]('(<' + $tag + '>\s*<width value=")(\d+)(" />\s*<height value=")(\d+)')
                $new = $re.Replace($new, { param($m) $m.Groups[1].Value + $w + $m.Groups[3].Value + $h }, 1)
            }
            if ($new -eq $text) { continue }
            $bak = "$xml.bak"
            if (-not (Test-Path -LiteralPath $bak)) { Copy-Item -LiteralPath $xml -Destination $bak }
            [System.IO.File]::WriteAllText($xml, $new, (New-Object System.Text.UTF8Encoding($false)))
            Write-Host "Saved screen and interface size -> $want (interface layout; -KeepSettings: leave it)"
        } catch {
            Write-Host "Could not set the saved screen size in ${xml}: $($_.Exception.Message)" -ForegroundColor Yellow
        }
    }
}
Write-Host ('Switches: ' + $(if ($tests) { $tests -join ', ' } else { 'none (plain start)' }))
# -Extra "NAME=value;NAME=value": any settings, last word (like -More, but works through powershell -File)
foreach ($pair in ($Extra -split ';')) {
    if ($pair -match '^\s*(\w+)\s*=(.*)$') { $set[$Matches[1]] = $Matches[2].Trim(); $tests += $pair.Trim() }
}
if ($Extra) { Write-Host ("With -Extra: " + $Extra) }
foreach ($k in $More.Keys) { $set[$k] = [string]$More[$k] }
foreach ($k in $set.Keys) { Set-Item -Path "Env:$k" -Value $set[$k] }

# Shaders translated ahead, when needed: the mark holds what the translations depend on that this script knows of
# (the build and the settings that change the translation).
$rpf = Join-Path $Game 'shaders.rpf'
$mark = Join-Path $Cache 'scarlett-shaders-ahead.txt'
$built = Get-Item -LiteralPath $Victory
$stamp = '{0}|{1}|{2}|probe={3}|rays={4}|water={5}{6}' -f $built.Length, $built.LastWriteTimeUtc.Ticks, $Build, $set['VICTORY_PROBE_RAYS'], $set['VICTORY_BVH_BUILDER'], $env:VICTORY_WATER_TILE_SLOTS, $env:VICTORY_THREAD_TICKET
$have = if (Test-Path -LiteralPath $mark) { Get-Content -LiteralPath $mark -TotalCount 1 } else { '' }
if (-not $NoPrecompile -and $have -ne $stamp) {
    if (Test-Path -LiteralPath $rpf -PathType Leaf) {
        Write-Host 'Translating the game''s shaders ahead (needed once per build and setting; a few minutes)...'
        & $Victory shaders $rpf
        if ($LASTEXITCODE -eq 0) {
            Set-Content -LiteralPath $mark -Value $stamp -Encoding utf8
        } else {
            Write-Warning 'Translating ahead failed; the shaders will be translated while playing instead.'
        }
    } else {
        Write-Warning "No shaders.rpf in ${Game}: the shaders will be translated while playing."
    }
}
if ($OnlyPrecompile) { exit 0 }

$console = if ($SeriesS) { 'series-s' } else { 'series-x' }
Write-Host ("{3} mode, {0} build, ray tracing {1}, memory hooks {2}" -f $Build, $(if ($RayTracing) { 'on' } else { 'off' }), $(if ($Hooks -and -not $NoHooks) { 'on' } else { 'off' }), $(if ($SeriesS) { 'Series S' } else { 'Series X' }))
Write-Host "Cache: $Cache"
Write-Host "Saves: $Data"
& $Victory run $exe --console $console --execute
exit $LASTEXITCODE
