# Запуск игры сразу в техническом секторе (проверка концовки): новый мир с зерном мира
# пользователя в отдельной папке сохранений (настоящие миры не трогает), люк открыт.
#   powershell -File scripts\sector.ps1            сразу в сектор
#   powershell -File scripts\sector.ps1 -At hq     у входа в главный корпус Velora
#   ... -At hq -Spectator                          то же в режиме наблюдателя (player_0)
#   ... -At hq -Creative                           то же в креативе
param([string]$At = "sector", [switch]$Spectator, [switch]$Creative, [switch]$Ending)
$root = Split-Path -Parent $PSScriptRoot
$env:BEVY_ASSET_ROOT = $root
$env:DREAMORE_DATA = Join-Path $root "builds\sector_test"
$env:DREAMORE_NEW = "1"
$env:DREAMORE_SEED = "1545077405"
$env:DREAMORE_NO_INTRO = "1"
$env:DREAMORE_SECTOR = $At
if ($Spectator) { $env:DREAMORE_SPECTATOR = "1" } else { Remove-Item Env:DREAMORE_SPECTATOR -ErrorAction SilentlyContinue }
if ($Creative) { $env:DREAMORE_CREATIVE = "1" } else { Remove-Item Env:DREAMORE_CREATIVE -ErrorAction SilentlyContinue }
Remove-Item Env:ELECTRON_RUN_AS_NODE -ErrorAction SilentlyContinue
if ($Ending) { $env:DREAMORE_ENDING = "1" } else { Remove-Item Env:DREAMORE_ENDING -ErrorAction SilentlyContinue }
Remove-Item -Recurse -Force $env:DREAMORE_DATA -ErrorAction SilentlyContinue
Start-Process (Join-Path $root "target\release\dreamore.exe") -WorkingDirectory $root
