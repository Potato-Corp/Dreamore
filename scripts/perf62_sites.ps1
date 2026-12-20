# Замер FPS у построек Update 6.2, Древа и в шахте, без vsync, 1920x1080 (дополнение к perf62.ps1).
#   powershell -File scripts\perf62_sites.ps1 [-Only king,fort] [-Gpu] [-Exe <путь>] [-Tag after]
# -Gpu: ещё и проходы GPU и CHURN (что меняется каждый кадр) в %TEMP%\dreamore_perfs_<точка>.txt; FPS при этом ниже.
# Итог: shots\perf62_sites_<Tag>.txt
param([string[]]$Only = @(), [switch]$Gpu, [string]$Exe = "", [string]$Tag = "now")
$root = Split-Path -Parent $PSScriptRoot
if (-not $Exe) { $Exe = Join-Path $root "target\release\dreamore.exe" }
Remove-Item Env:ELECTRON_RUN_AS_NODE -ErrorAction SilentlyContinue
$env:BEVY_ASSET_ROOT = $root
$env:DREAMORE_FRAME = "400"
$env:DREAMORE_NOVSYNC = "1"
$env:DREAMORE_WINDOW_SIZE = "1920x1080"
$env:DREAMORE_SEED = "12345"
$env:DREAMORE_NO_INTRO = "1"
if ($Gpu) { $env:DREAMORE_GPU = "1" }
. "$PSScriptRoot\quiet.ps1"
$out = Join-Path $root "shots\perf62_sites_$Tag.txt"
# имя, постройка (или пусто), поза, поворот, время
$points = @(
    @("camp",       "", "0,20,-20,0,-10", "0", "600"),
    @("camp_turn",  "", "0,20,-20,0,-10", "120", "600"),
    @("king",       "king_tree", "0,4,-24,180,12", "0", "600"),
    @("king_night", "king_tree", "0,4,-24,180,12", "0", "1500"),
    @("king_turn",  "king_tree", "0,4,-24,180,12", "120", "600"),
    @("ruins1",     "sunken_ruins:1", "0,3,-12,180,0", "0", "600"),
    @("ruins3",     "sunken_ruins:3", "0,3,-12,180,0", "0", "600"),
    @("boat",       "trading_boat", "0,4,-12,180,-10", "0", "600"),
    @("fort_gate",  "underground_fortress", "0,3,-12,180,-5", "0", "600"),
    @("fort_in",    "underground_fortress", "0,-10.2,26,180,0", "0", "600"),
    @("fort_turn",  "underground_fortress", "0,-10.2,26,180,0", "120", "600"),
    @("mine1",      "", "3,-16.4,-17,0,-5", "0", "600"),
    @("mine3",      "", "3,-48.4,-17,0,-5", "0", "600"),
    @("mine5",      "", "3,-80.4,-17,0,-5", "0", "600"),
    @("mine5_turn", "", "3,-80.4,-17,0,-5", "120", "600")
)
$Only = @($Only | ForEach-Object { $_ -split "," })
if ($Only.Count) { $points = @($points | Where-Object { $n = $_[0]; $Only | Where-Object { $n -like "$_*" } }) }
"$(Get-Date -Format s) $Exe gpu=$Gpu" | Out-File $out -Encoding utf8
foreach ($p in $points) {
    if ($p[1]) { $env:DREAMORE_POSE_SITE = $p[1] } else { Remove-Item Env:DREAMORE_POSE_SITE -ErrorAction SilentlyContinue }
    $env:DREAMORE_POSE = $p[2]; $env:DREAMORE_SPIN = $p[3]; $env:DREAMORE_TIME = $p[4]
    $env:DREAMORE_SHOT = Join-Path $root "shots\perfs_$($p[0]).png"
    $log = Join-Path $env:TEMP "dreamore_perfs_$($p[0]).txt"
    Start-Quiet $Exe $log | Where-Object { $_ -is [string] }
    $fps = (Get-Content $log | Select-String "SHOT FPS" | Select-Object -Last 1).Line -replace '.*SHOT ', ''
    $row = "{0,-12} {1}" -f $p[0], $fps
    $row; $row | Out-File $out -Append -Encoding utf8
}
