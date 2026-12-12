# Картинки минералов для сайта: снимает каждый самородок тестового мира крупным планом
# и кладёт в wiki\img\minerals\<id>.png (+ index.json). Нужен собранный debug exe.
# Запуск: powershell -File scripts\mineral_pics.ps1   (-Only ruby,emerald — только эти)
param([string]$Only = "")
$root = Split-Path $PSScriptRoot -Parent
Set-Location $root
$env:DREAMORE_SEED = "2119633693"

$poses = python tools\mineral_pics.py poses
foreach ($line in $poses) {
    $id, $pose = $line -split " ", 2
    if ($Only -and -not (($Only -split ",") -contains $id)) { continue }
    powershell -File scripts\shot.ps1 -Name "m_$id" -Time 600 -Pose $pose -Frame 240 | Select-String "NO SHOT|panic"
}
python tools\mineral_pics.py crop
