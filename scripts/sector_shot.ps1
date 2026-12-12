# Снимок внутри технического сектора: поза в осях сектора (пол на y = 0), мир пользователя.
#   powershell -File scripts\sector_shot.ps1 -Name bend -Pose "20,1.6,5.5,-90,0"
param([Parameter(Mandatory = $true)][string]$Name, [string]$Pose = "0,1.6,29,0,0", [string]$Frame = "300", [string]$Chat = "")
$root = Split-Path -Parent $PSScriptRoot
$env:DREAMORE_SEED = "1545077405"
$env:DREAMORE_DATA = Join-Path $root "builds\sector_shot"
$env:DREAMORE_NEW = "1"
$env:DREAMORE_NO_INTRO = "1"
$env:DREAMORE_POSE_SECTOR = "1"
Remove-Item -Recurse -Force $env:DREAMORE_DATA -ErrorAction SilentlyContinue
& "$PSScriptRoot\shot.ps1" -Name $Name -Pose $Pose -Frame $Frame -Chat $Chat
Remove-Item Env:DREAMORE_POSE_SECTOR, Env:DREAMORE_SEED, Env:DREAMORE_DATA, Env:DREAMORE_NEW -ErrorAction SilentlyContinue
