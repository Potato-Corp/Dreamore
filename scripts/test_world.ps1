# Тестовый мир пользователя (настоящая папка данных): powershell -File scripts\test_world.ps1
$root = Split-Path -Parent $PSScriptRoot
Remove-Item Env:DREAMORE_DATA, Env:DREAMORE_SECTOR, Env:DREAMORE_SPECTATOR, Env:DREAMORE_CREATIVE -ErrorAction SilentlyContinue
$env:DREAMORE_TEST = "1"
Start-Process (Join-Path $root "target\release\dreamore.exe") -WorkingDirectory $root
