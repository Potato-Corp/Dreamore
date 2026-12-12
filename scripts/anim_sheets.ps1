# Плёнка кадров анимаций рук: для каждого инструмента каждый клип в 12 долях, листы в
# target\anim_sheets\<инструмент>_<клип>.png. Нужен собранный target\debug\dreamore.exe.
#   powershell -File scripts\anim_sheets.ps1                 # все
#   powershell -File scripts\anim_sheets.ps1 -Tools axe,sword
param(
    [string[]]$Tools = @("pickaxe", "axe", "sword", "scythe", "hammer"),
    [string]$Pose = "0,40,0,0,4",
    [string]$Time = "600",
    # Только клипы с этим началом имени (например inspect) и кадров на клип.
    [string]$Only = "",
    [int]$Count = 12
)
$root = Split-Path -Parent $PSScriptRoot
$frames = Join-Path $root "target\anim_sheets\frames"
New-Item -ItemType Directory -Force $frames | Out-Null
$env:BEVY_ASSET_ROOT = $root
$env:DREAMORE_TIME = $Time
$env:DREAMORE_POSE = $Pose
$env:DREAMORE_FRAME = "100000"
$env:DREAMORE_SHOT = Join-Path $frames "unused.png"
$env:DREAMORE_FILMSTRIP_DIR = $frames
$env:DREAMORE_FILM_ONLY = $Only
$env:DREAMORE_FILM_N = "$Count"
Remove-Item Env:DREAMORE_CHAT -ErrorAction SilentlyContinue
Remove-Item Env:ELECTRON_RUN_AS_NODE -ErrorAction SilentlyContinue
foreach ($t in ($Tools -join "," -split ",")) {
    Get-ChildItem $frames -Filter "${t}_*.png" -ErrorAction SilentlyContinue | Remove-Item
    $env:DREAMORE_FILMSTRIP = $t
    $log = Join-Path $env:TEMP "dreamore_film_$t.txt"
    . "$PSScriptRoot\quiet.ps1"; $q = Start-Quiet (Join-Path $root "target\debug\dreamore.exe") $log; $q | Where-Object { $_ -is [string] }
    Get-Content $log | Select-String -Pattern "ERROR|panic|WARN.*animations" | Select-Object -First 10 | ForEach-Object { $_.Line.Substring(0, [Math]::Min(400, $_.Line.Length)) }
}
python (Join-Path $root "tools\anim_sheets.py") $frames (Join-Path $root "target\anim_sheets")

