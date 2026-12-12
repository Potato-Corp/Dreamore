# Сайт-справочник Dreamore: обновляет данные из игры и открывает http://localhost:8765/wiki/
# Запуск: powershell -File scripts\wiki.ps1   (-NoExport — без пересборки данных, -NoOpen — не открывать браузер)
# Окно оставить открытым: пока оно открыто, сайт работает. Закрыть окно — сайт выключится.
param([switch]$NoExport, [switch]$NoOpen, [int]$Port = 8765)

$root = Split-Path $PSScriptRoot -Parent
Set-Location $root
$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"

if (-not $NoExport) {
    Write-Host "Беру данные минералов из игры..."
    cargo test --quiet export_wiki -- --ignored | Out-Null
    if ($LASTEXITCODE -ne 0) { Write-Host "Не удалось выгрузить данные, показываю старые." }
}

$url = "http://localhost:$Port/wiki/"
Write-Host "Сайт: $url  (закрой это окно, чтобы выключить)"
if (-not $NoOpen) { Start-Process $url }
python -m http.server $Port --bind 127.0.0.1 --directory $root
