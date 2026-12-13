# Ролик финала (дроп с дрейфом логотипа) со звуком: игра снимает каждый кадр с шагом 1/60 с
# (src/sector/ending.rs, `film`), ffmpeg склеивает 60 к/с и кладёт песню титров с той же секунды.
# Окно за краем экрана, фокус не берёт. Пример: powershell -File scripts\ending_film.ps1 -From 56 -To 82
param([double]$From = 56, [double]$To = 82, [string]$Out = "")
$root = Split-Path -Parent $PSScriptRoot
$dir = Join-Path $root "shots\ending_film"
Remove-Item -Recurse -Force $dir -ErrorAction SilentlyContinue
$env:BEVY_ASSET_ROOT = $root
$env:DREAMORE_DATA = Join-Path $root "builds\ending_film"
Remove-Item -Recurse -Force $env:DREAMORE_DATA -ErrorAction SilentlyContinue
$env:DREAMORE_NEW = "1"
$env:DREAMORE_SEED = "1545077405"
$env:DREAMORE_NO_INTRO = "1"
$env:DREAMORE_SECTOR = "sector"
$env:DREAMORE_SPECTATOR = "1"
$env:DREAMORE_ENDING = "$From"
$env:DREAMORE_ENDING_FILM = $dir
$env:DREAMORE_ENDING_FILM_TO = "$To"
$env:DREAMORE_QUIET = "1"
$env:DREAMORE_WINDOW_SIZE = "1920x1080"
Remove-Item Env:DREAMORE_SHOT -ErrorAction SilentlyContinue
Remove-Item Env:ELECTRON_RUN_AS_NODE -ErrorAction SilentlyContinue
$log = Join-Path $env:TEMP "dreamore_ending_film.txt"
. "$PSScriptRoot\quiet.ps1"; $q = Start-Quiet (Join-Path $root "target\release\dreamore.exe") $log; $q | Where-Object { $_ -is [string] }
$start = (Get-Content $log | Select-String -Pattern "FILM START ([0-9.]+)" | Select-Object -First 1).Matches.Groups[1].Value
Get-Content $log | Select-String -Pattern "FILM|panic|ERROR" | Select-Object -First 5 | ForEach-Object { $_.Line }
if (-not $start) { "нет кадров"; exit 1 }
if (-not $Out) { $Out = Join-Path $root "shots\ending_drop.mp4" }
$song = Get-ChildItem (Join-Path $root "assets\music\credits") -File | Where-Object { $_.Extension -in ".ogg", ".mp3" } | Sort-Object Name | Select-Object -First 1
ffmpeg -y -loglevel error -framerate 60 -i (Join-Path $dir "f%05d.png") -ss $start -i $song.FullName -map 0:v -map 1:a -c:v libx264 -preset slow -crf 16 -pix_fmt yuv420p -c:a aac -b:a 256k -shortest $Out
"видео: $Out"
