# HotScarlett launcher. Most people never run this directly: double-click Play-HotScarlett.cmd, and set what
# you want in settings.txt (made from settings.example.txt on the first start). Everything below is for testing.
#
# What a start does, in order:
#   1. reads settings.txt (a command-line option wins over it);
#   2. asks for your dump's folder once if settings.txt has none (and saves it there);
#   3. builds hotscarlett.exe if the source changed (needs Rust and the C++ build tools; see README.md);
#      a start with nothing changed skips this in a second or two;
#   4. translates the game's shaders ahead when needed (first start, new build, ray tracing switched):
#      a few minutes, once;
#   5. prepares the graphics (the game's pipelines) so that nothing compiles while you play: on the very first
#      start the game opens, loads for about a minute and closes by itself, then every pipeline is built
#      (10-30 minutes, once). After a driver or HotScarlett update only the rebuild runs again; pipelines met
#      for the first time while playing are recorded and built at the next start. The first start asks whether
#      to do this (settings.txt "prepare = yes") or to start at once ("prepare = no": only what a run drew with
#      is built before the next start);
#   6. starts the game.
#
# Options (all optional; the settings.txt line for each in brackets):
# -Game dir        your dump: the folder with game_scarlett_master.exe [game]
# -SeriesS         Series S mode: 1080p output, lighter on the card and memory [console = s]
# -Dlss mode       DLSS on RTX cards: quality, balanced, performance or dlaa [dlss]. The output stays 3840x2160
#                  (quality draws the scene at 2560x1440, as a Series X does), so the interface is right.
# -Streamline dir  NVIDIA Streamline's bin\x64 folder (sl.interposer.dll, sl.dlss.dll, nvngx_dlss.dll) [streamline]
# -DlssPreset X    DLSS model preset, K and later = the transformer models [dlss_preset]
# -RayTracing      the game's own ray tracing: better light, much slower [ray_tracing = on]
# -NativeKeys f    native keyboard and mouse with the key file f [keys]; without it the keyboard acts as a pad
# -Panel           the stats panel from the start (F3 shows and hides it anyway) [panel = on]
# -Extra "A=1;B=2" any VICTORY_ settings, for testing [extra]
# -NoBuild         do not build, use the exe as it is
# -Build profile   diagfast (default: fastest, with the panel and logs), diag or release
#
# For testers of the layer itself:
# -DlssOutput 1440  OP-lite's 2560x1440 output with DLSS (cheaper, but the HUD comes out 1.5 times too big)
# -KeepSettings    leave the game's saved screen size alone (by default it is set to the output size)
# -Program path    another hotscarlett.exe than target\<Build>\hotscarlett.exe
# -Cache dir       shader and pipeline caches (default %LOCALAPPDATA%\HotScarlett\cache)
# -Data dir        saves (default %LOCALAPPDATA%\victory\data)
# -Bare            none of the standing settings: only the folders (an A/B test of all of them at once)
# -AutoStart       presses through the start screens by itself
# -NoProbeRays     with ray tracing off, the light probes not activated (bushes and palms then glow violet)
# -Hooks / -NoHooks  the memory hooks: faster, but a few small textures can show old contents for a moment
# -NoPrecompile / -OnlyPrecompile  skip steps 4 and 5 / do only steps 4 and 5
# -RefreshEach     host copies refreshed at each use, not once per list
# -NoBeside        the title's writes next to the write guards open the guarded block, as before
# -BackMaxKB n     shader writes to ranges over n KiB are not copied back (default 256; -1: all)
# -NoWaterFix      the water's shader fixes off
# -SkipWaterLight  the two water light programs left out (old workaround)
# -PortConstants   the title's 32-bit graphics heap used in place by the card (measured slower)
# -More @{...}     other settings, last word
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
    [string]$Program = '',
    [switch]$NoBuild,
    [switch]$Panel,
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

# 1. settings.txt: "name = value" lines; made from settings.example.txt on the first start. An option given on
# the command line wins over its line.
$settingsFile = Join-Path $root 'settings.txt'
if (-not (Test-Path -LiteralPath $settingsFile)) {
    Copy-Item -LiteralPath (Join-Path $root 'settings.example.txt') -Destination $settingsFile
    Write-Host "Made settings.txt (your settings: edit it with Notepad, then start again)."
}
$conf = @{}
foreach ($line in Get-Content -LiteralPath $settingsFile) {
    if ($line -match '^\s*([a-z_]+)\s*=\s*(.*?)\s*$') { $conf[$Matches[1]] = $Matches[2].Trim('"') }
}
function Setting([string]$name) { if ($conf.ContainsKey($name)) { $conf[$name] } else { '' } }
function SettingOn([string]$name) { (Setting $name) -match '^(on|yes|true|1)$' }
function SaveSetting([string]$name, [string]$value) {
    $lines = @(Get-Content -LiteralPath $settingsFile)
    $found = $false
    for ($i = 0; $i -lt $lines.Count; $i++) {
        if ($lines[$i] -match "^\s*$name\s*=") { $lines[$i] = "$name = $value"; $found = $true; break }
    }
    if (-not $found) { $lines += "$name = $value" }
    Set-Content -LiteralPath $settingsFile -Value $lines -Encoding utf8
}
$given = $PSBoundParameters
if (-not $given.ContainsKey('Game')) { $Game = Setting 'game' }
if (-not $given.ContainsKey('SeriesS') -and (Setting 'console') -match '^(s|series ?s)$') { $SeriesS = $true }
if (-not $given.ContainsKey('Dlss')) {
    $d = (Setting 'dlss').ToLower()
    if ($d -in 'quality', 'balanced', 'performance', 'dlaa') { $Dlss = $d }
    elseif ($d -and $d -ne 'off') { throw "settings.txt: dlss = $d is not one of off, quality, balanced, performance, dlaa" }
}
if (-not $given.ContainsKey('Streamline') -and (Setting 'streamline')) { $Streamline = Setting 'streamline' }
if (-not $given.ContainsKey('DlssPreset') -and (Setting 'dlss_preset') -match '^[A-Oa-o]$') { $DlssPreset = Setting 'dlss_preset' }
if (-not $given.ContainsKey('RayTracing') -and (SettingOn 'ray_tracing')) { $RayTracing = $true }
if (-not $given.ContainsKey('NativeKeys')) {
    $k = Setting 'keys'
    if ($k -and $k -ne 'pad') { $NativeKeys = if ([System.IO.Path]::IsPathRooted($k)) { $k } else { Join-Path $root $k } }
}
if (-not $given.ContainsKey('Panel') -and (SettingOn 'panel')) { $Panel = $true }
if (-not $given.ContainsKey('Extra') -and (Setting 'extra')) { $Extra = Setting 'extra' }

# 2. The dump's folder: asked for once (a folder picker), then kept in settings.txt. An older game-folder.txt
# is taken over.
$old = Join-Path $root 'game-folder.txt'
if (-not $Game -and (Test-Path -LiteralPath $old)) { $Game = (Get-Content -LiteralPath $old -TotalCount 1) }
if (-not $Game) {
    Add-Type -AssemblyName System.Windows.Forms
    $pick = New-Object System.Windows.Forms.FolderBrowserDialog
    $pick.Description = 'HotScarlett: pick your dump''s folder (the one with game_scarlett_master.exe)'
    $pick.ShowNewFolderButton = $false
    if ($pick.ShowDialog() -ne [System.Windows.Forms.DialogResult]::OK) { throw 'No game folder picked. Set "game =" in settings.txt, or start again and pick it.' }
    $Game = $pick.SelectedPath
}
$Game = $Game.Trim().Trim('"')
if ((Test-Path -LiteralPath $Game -PathType Leaf) -and $Game.EndsWith('.exe')) { $Game = Split-Path -Parent $Game }
$exe = Join-Path $Game 'game_scarlett_master.exe'
if (-not (Test-Path -LiteralPath $exe -PathType Leaf)) {
    throw "No game_scarlett_master.exe in $Game. Fix the ""game ="" line in settings.txt: it is the folder of your dump."
}
if ((Setting 'game') -ne $Game) { SaveSetting 'game' $Game; Write-Host "Game folder saved in settings.txt: $Game" }

# The graphics before the first start (step 5), asked here, before the long steps. settings.txt "prepare":
# yes (all of them, before the first start), no (start at once; the pipelines a run
# drew with are built before the next start, a minute or so), or empty: asked once, the answer kept there.
$prepare = (Setting 'prepare').ToLower()
if (-not $NoPrecompile -and $prepare -notin 'yes', 'no') {
    Write-Host ''
    Write-Host 'How do you want to start?' -ForegroundColor Cyan
    Write-Host '  1  Prepare all graphics now (recommended): 10-30 minutes once, then smooth from the first time you play.'
    Write-Host '  2  Start as soon as possible: the game opens now, but stutters while its graphics compile during'
    Write-Host '     the first sessions (what you met gets prepared before each next start).'
    do { $answer = (Read-Host 'Type 1 or 2 and press Enter (Enter alone = 1)').Trim() } while ($answer -notin '', '1', '2')
    $prepare = if ($answer -eq '2') { 'no' } else { 'yes' }
    SaveSetting 'prepare' $prepare
    Write-Host "Saved in settings.txt (prepare = $prepare); change it there any time."
}

# 3. Build when the source changed (cargo finds out by itself; nothing changed: a second or two).
$features = if ($Build -eq 'release') { 'mimalloc' } else { 'diagnostics,mimalloc' }
$buildCommand = "cargo build --profile $Build -p victory --features $features --locked"
if (-not $Program) { $Program = Join-Path $root "target\$Build\hotscarlett.exe" }
$cargo = Get-Command cargo -ErrorAction SilentlyContinue
if (-not $NoBuild -and -not $given.ContainsKey('Program')) {
    if ($cargo) {
        if (-not (Test-Path -LiteralPath $Program)) {
            Write-Host 'Building HotScarlett: the first build takes 5-15 minutes.' -ForegroundColor Cyan
        } else {
            Write-Host 'Checking the build: a few seconds, or 5-15 minutes after an update (only what changed is rebuilt).' -ForegroundColor Cyan
        }
        Write-Host 'The last step (victory-gpu, then the link) shows no progress for several minutes: it is working, not stuck.' -ForegroundColor Cyan
        Push-Location $root
        try { & cargo build --profile $Build -p victory --features $features --locked } finally { Pop-Location }
        if ($LASTEXITCODE -ne 0) { throw "The build failed (see above). The command was: $buildCommand" }
    } elseif (-not (Test-Path -LiteralPath $Program)) {
        Write-Host ''
        Write-Host 'HotScarlett is not built yet, and Rust is not installed. You need, once:' -ForegroundColor Yellow
        Write-Host '  1. Visual Studio Build Tools with "Desktop development with C++"'
        Write-Host '  2. Rust (rustup)'
        Write-Host 'Both can be installed with these two commands in a PowerShell window:'
        Write-Host '  winget install Microsoft.VisualStudio.2022.BuildTools --override "--quiet --wait --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"'
        Write-Host '  winget install Rustlang.Rustup'
        Write-Host 'Then close this window, open a new one, and start Play-HotScarlett.cmd again.'
        exit 1
    }
}
if (-not (Test-Path -LiteralPath $Program -PathType Leaf)) { throw "No $Program. Build it: $buildCommand" }
$Victory = $Program

# Caches: %LOCALAPPDATA%\HotScarlett\cache; an existing one of the earlier name is used as it is (no recompiling).
if (-not $Cache) {
    $Cache = Join-Path $env:LOCALAPPDATA 'HotScarlett\cache'
    $earlier = Join-Path $env:LOCALAPPDATA 'victory-scarlett-op\cache'
    if (-not (Test-Path -LiteralPath $Cache) -and (Test-Path -LiteralPath $earlier)) { $Cache = $earlier }
}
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
# Every pipeline the game creates is written down (step 5 builds them before the next start).
$set.VICTORY_PIPELINE_BOOK = '1'
if ($Panel) { $set.VICTORY_PANEL = '1' }
if ($AutoStart) {
    $set.VICTORY_AUTO_INPUT = 'd>=15,rep(A,1,d<10),w3,d>=20,w1,rep(A,1,d>=35),w1.5,Down,w7,Down,w0.6,A,w1.5,A,w0.7,Down,w0.5,A,w0.7,Down,w0.5,A'
}
$tests = @()
if ($NativeKeys) {
    if (-not (Test-Path -LiteralPath $NativeKeys)) { throw "-NativeKeys: no file $NativeKeys" }
    $set.VICTORY_KEYBOARD_EVENTS = '1'; $set.VICTORY_NATIVE_INPUT = '1'; $set.VICTORY_NATIVE_KEYS = (Resolve-Path -LiteralPath $NativeKeys).Path
    $tests += 'NativeKeys'
}
# Series S: DLSS takes the title's own FSR4 (1280x720 -> 1920x1080), no image patch (apps/victory/src/run.rs).
if ($Dlss) {
    if (-not $Streamline -or -not (Test-Path -LiteralPath (Join-Path $Streamline 'sl.interposer.dll'))) {
        throw "DLSS needs NVIDIA Streamline: download it from https://github.com/NVIDIA-RTX/Streamline/releases, unzip it, and put its bin\x64 folder (the one with sl.interposer.dll) on the ""streamline ="" line of settings.txt"
    }
    $set.VICTORY_DLSS = $Dlss; $set.VICTORY_STREAMLINE_DIR = $Streamline; $tests += "DLSS=$Dlss"
    if ($SeriesS) { $tests += 'output 1080p (Series S)' }
    elseif ($DlssOutput -eq '4k') { $set.VICTORY_DLSS_OUTPUT = '4k'; $tests += 'output 4K' } else { $tests += 'output 1440p' }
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
        Write-Host 'Translating the game''s shaders ahead: a few minutes, once per build and setting. Later starts skip this.'
        # (This PC freezes under all-core load: at most 6 jobs.)
        & $Victory shaders --jobs 6 $rpf
        if ($LASTEXITCODE -eq 0) {
            Set-Content -LiteralPath $mark -Value $stamp -Encoding utf8
        } else {
            Write-Warning 'Translating ahead failed; the shaders will be translated while playing instead.'
        }
    } else {
        Write-Warning "No shaders.rpf in ${Game}: the shaders will be translated while playing."
    }
}
$console = if ($SeriesS) { 'series-s' } else { 'series-x' }

# 5. Graphics prepared ahead: the game's pipelines built before it starts, in processes of their own (a driver
# compiler that crashes costs one pipeline, not the game). The first start learns them by booting the game once.
if (-not $NoPrecompile -and $prepare -eq 'no') {
    & $Victory warm --used --jobs 4
    if ($LASTEXITCODE -ne 0) { Write-Warning 'Preparing the graphics did not finish; what is missing compiles while playing.' }
}
if (-not $NoPrecompile -and $prepare -eq 'yes') {
    $known = Join-Path $Cache 'pipelines\known-pipelines.bin'
    if (-not (Test-Path -LiteralPath $known) -or (Get-Item -LiteralPath $known).Length -lt 1MB) {
        Write-Host ''
        Write-Host 'First start: preparing the graphics, so nothing has to compile while you play.' -ForegroundColor Cyan
        Write-Host 'The game opens, loads for about a minute and closes by itself. Then the graphics are built:' -ForegroundColor Cyan
        Write-Host 'about 10-30 minutes, only this once. Please don''t close anything meanwhile.' -ForegroundColor Cyan
        $env:VICTORY_PREPARE = '1'
        & $Victory run $exe --console $console --execute
        $code = $LASTEXITCODE
        Remove-Item Env:VICTORY_PREPARE
        if ($code -eq 3) { Write-Warning 'The game took long to load; going on with what it made.' }
        elseif ($code -ne 0) { Write-Warning "The preparing start ended with code $code; going on (the rest compiles while playing)." }
    }
    & $Victory warm
    if ($LASTEXITCODE -ne 0) { Write-Warning 'Preparing the graphics did not finish; what is missing compiles while playing.' }
}
if ($OnlyPrecompile) { exit 0 }
Write-Host ("{3} mode, {0} build, ray tracing {1}, memory hooks {2}" -f $Build, $(if ($RayTracing) { 'on' } else { 'off' }), $(if ($Hooks -and -not $NoHooks) { 'on' } else { 'off' }), $(if ($SeriesS) { 'Series S' } else { 'Series X' }))
Write-Host "Cache: $Cache"
Write-Host 'F3 shows the stats panel. Close the game window to stop.'
Write-Host "Saves: $Data"
& $Victory run $exe --console $console --execute
exit $LASTEXITCODE
