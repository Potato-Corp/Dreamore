# Галерея окон станций: верстак, печь, сундук с примерами в 1080p и 1440p -> shots\ui_<станция>_<размер>.png.
# Нужен собранный target\debug\dreamore.exe.  powershell -File scripts\ui_gallery.ps1
param([string[]]$Sizes = @("1920x1080", "2560x1440"), [string[]]$Stations = @("workbench", "furnace", "chest"))
$root = Split-Path -Parent $PSScriptRoot
foreach ($size in ($Sizes -join "," -split ",")) {
    $env:DREAMORE_WINDOW_SIZE = $size
    foreach ($st in ($Stations -join "," -split ",")) {
        $name = "ui_${st}_" + $size.Split("x")[1]
        powershell -File (Join-Path $root "scripts\shot.ps1") -Name $name -Pose none -Chat "/gallery $st" | Select-String "saved|NO SHOT|panic"
    }
}
Remove-Item Env:DREAMORE_WINDOW_SIZE -ErrorAction SilentlyContinue
