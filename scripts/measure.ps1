# (wip-perf) A measured run: starts the game through play-scarlett.ps1 with every argument given here passed on,
# and writes everything the layer prints into runs\measure-<date>-<time>.log (the window stays empty meanwhile).
#
#   .\scripts\measure.ps1                       the baseline: no options
#   .\scripts\measure.ps1 -BackMaxKB -1       any play-scarlett.ps1 options
#
# Play for about two minutes in one spot (walk and turn a little), then close the game. The diagnostics build
# logs, every 5 seconds: the frame line (fps, ms per frame, preparing, copies, copying back), the ten memory ranges
# copied most ("copied from ..."), the bytes over the bus per range ("host copies over the bus"), and the memory
# lines. Saves come from %LOCALAPPDATA%\victory\data unless -Data is given.
$root = Split-Path -Parent $PSScriptRoot
$runs = Join-Path $root 'runs'
New-Item -ItemType Directory -Force -Path $runs | Out-Null
$log = Join-Path $runs ('measure-{0:yyyyMMdd-HHmmss}.log' -f (Get-Date))
$pass = @($args)
if (-not ($pass -contains '-Data')) { $pass += @('-Data', (Join-Path $env:LOCALAPPDATA 'victory\data')) }
# Quoted for cmd: arguments with spaces in quotes
$quoted = ($pass | ForEach-Object { if ("$_" -match '\s') { '"' + $_ + '"' } else { "$_" } }) -join ' '
$header = "# measure.ps1 {0:yyyy-MM-dd HH:mm:ss} args: {1}" -f (Get-Date), $quoted
Set-Content -LiteralPath $log -Value $header -Encoding ascii
Write-Host "Logging to $log"
Write-Host 'The window stays empty while the game runs. Play about two minutes, then close the game.'
$play = Join-Path $PSScriptRoot 'play-scarlett.ps1'
cmd /c "powershell -NoProfile -ExecutionPolicy Bypass -File `"$play`" $quoted >> `"$log`" 2>&1"
Write-Host "Done: $log"
