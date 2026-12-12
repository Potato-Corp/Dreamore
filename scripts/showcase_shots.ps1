# Снимки сцены-витрины: все позы референсов + каждая со сдвигом камеры на 5 мм.
# Потом tools/compare_shots.py собирает листы «снимок | референс» и карту изменившихся пикселей.
#   powershell -File scripts\showcase_shots.ps1
$root = Split-Path -Parent $PSScriptRoot
$out = Join-Path $root "target\shots"
New-Item -ItemType Directory -Force $out | Out-Null
$env:BEVY_ASSET_ROOT = $root
$env:DREAMORE_SHOWCASE = "1"
$env:DREAMORE_SHOWCASE_SHOTS = $out
Remove-Item Env:ELECTRON_RUN_AS_NODE -ErrorAction SilentlyContinue
$log = Join-Path $env:TEMP "dreamore_showcase.txt"
. "$PSScriptRoot\quiet.ps1"; $q = Start-Quiet (Join-Path $root "target\debug\dreamore.exe") $log; $q | Where-Object { $_ -is [string] }
Get-Content $log | Select-String -Pattern "ERROR|panic|WARN|пиксельная" | Select-Object -First 20 | ForEach-Object { $_.Line.Substring(0, [Math]::Min(300, $_.Line.Length)) }
python (Join-Path $root "tools\compare_shots.py") $out
