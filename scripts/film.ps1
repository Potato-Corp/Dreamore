# Запись кадров обычной игры (меню, заставка, вход и выход из мира) — модуль src/film.rs.
# Пример: powershell -File scripts\film.ps1 -Name boot -To 360 -Every 3 -Data <копия сохранений>
#         -Do "200:load:w1796534886;700:title"
# Кадры — в shots\film_<Name>\. Окно за краем экрана, фокус не берёт.
param(
    [Parameter(Mandatory = $true)][string]$Name,
    [string]$From = "0",
    [string]$To = "600",
    [string]$Every = "2",
    [string]$Do = "",
    [string]$Data = "",
    [string]$Exe = "debug"
)
$root = Split-Path -Parent $PSScriptRoot
$dir = Join-Path $root "shots\film_$Name"
Remove-Item -Recurse -Force $dir -ErrorAction SilentlyContinue
$env:BEVY_ASSET_ROOT = $root
$env:DREAMORE_FILM = $dir
$env:DREAMORE_FILM_FROM = $From
$env:DREAMORE_FILM_TO = $To
$env:DREAMORE_FILM_EVERY = $Every
if ($Do) { $env:DREAMORE_FILM_DO = $Do } else { Remove-Item Env:DREAMORE_FILM_DO -ErrorAction SilentlyContinue }
if ($Data) { $env:DREAMORE_DATA = $Data }
Remove-Item Env:DREAMORE_SHOT -ErrorAction SilentlyContinue
Remove-Item Env:ELECTRON_RUN_AS_NODE -ErrorAction SilentlyContinue
$log = Join-Path $env:TEMP "dreamore_film_$Name.txt"
. "$PSScriptRoot\quiet.ps1"; $q = Start-Quiet (Join-Path $root "target\$Exe\dreamore.exe") $log; $q | Where-Object { $_ -is [string] }
Get-Content $log | Select-String -Pattern "ERROR|panic|FILM" | Select-Object -First 20 | ForEach-Object { $_.Line.Substring(0, [Math]::Min(400, $_.Line.Length)) }
"frames: " + (Get-ChildItem $dir -Filter *.png -ErrorAction SilentlyContinue).Count
