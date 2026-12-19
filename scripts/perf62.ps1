# Короткий замер FPS Update 6.2: остров и Test World, стоя и при повороте, без vsync, 1920x1080.
#   powershell -File scripts\perf62.ps1 [-Exe <путь>] [-Data <папка сохранений для Test World>]
# Перед замером закрыть игру и сборки: они занимают ядра. ~10 с на точку.
param([string]$Exe = "", [string]$Data = "")
$root = Split-Path -Parent $PSScriptRoot
if (-not $Exe) { $Exe = Join-Path $root "target\release\dreamore.exe" }
if (-not $Data) { $Data = Join-Path $env:TEMP "dreamore_perf_data" }
Remove-Item Env:ELECTRON_RUN_AS_NODE -ErrorAction SilentlyContinue
$env:BEVY_ASSET_ROOT = $root
$env:DREAMORE_FRAME = "400"
$env:DREAMORE_NOVSYNC = "1"
$env:DREAMORE_WINDOW_SIZE = "1920x1080"
. "$PSScriptRoot\quiet.ps1"
function Test-Point($name, $pose, $spin = "0", $time = "600") {
    $env:DREAMORE_SPIN = $spin
    $env:DREAMORE_TIME = $time
    $env:DREAMORE_POSE = $pose
    $env:DREAMORE_SHOT = Join-Path $root "shots\perf62_$name.png"
    $log = Join-Path $env:TEMP "dreamore_perf62_$name.txt"
    Start-Quiet $Exe $log | Where-Object { $_ -is [string] }
    $fps = (Get-Content $log | Select-String "SHOT FPS" | Select-Object -Last 1).Line -replace '.*SHOT ', ''
    "{0,-12} {1}" -f $name, $fps
}
$env:DREAMORE_SEED = "12345"
Test-Point "camp" "0,20,-20,0,-10"
Test-Point "camp_turn" "0,20,-20,0,-10" "120"
Test-Point "camp_night" "0,20,-20,0,-10" "0" "1500"
Test-Point "top" "0,55,0,0,-30"
Test-Point "amber" "0,45,-1430,0,-8"
Test-Point "mine1" "3,-16.4,-17,0,-5"
$env:DREAMORE_PATCH = "1"
$env:DREAMORE_SEED = "2591837953"
$env:DREAMORE_NO_INTRO = "1"
$env:DREAMORE_DATA = $Data
Test-Point "test_spawn" "0,20,0,0,-5"
Test-Point "test_decor" "10,21,55,0,-12"
Test-Point "test_turn" "10,21,55,0,-12" "120"
