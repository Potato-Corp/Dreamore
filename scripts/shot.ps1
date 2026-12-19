# Снимок кадра игры без игрока. Пример:
#   powershell -File scripts\shot.ps1 -Name beach -Time 600 -Pose "0,20,-50,0,-15"
# Время: секунды от рассвета (день 0..1200, ночь 1200..1800). Поза: x,y,z глаз, yaw, pitch в градусах.
# Снимок 640x360 сохраняется в shots\<Name>.png. Нужен собранный target\debug\dreamore.exe.
param(
    [Parameter(Mandatory = $true)][string]$Name,
    [string]$Time = "600",
    [string]$Pose = "0,20,0,0,-15",
    [string]$Splash = "",
    [string]$Chat = "",
    [string]$Frame = "300",
    [switch]$Release
)
$root = Split-Path -Parent $PSScriptRoot
$shots = Join-Path $root "shots"
New-Item -ItemType Directory -Force $shots | Out-Null
$env:BEVY_ASSET_ROOT = $root
$env:DREAMORE_SHOT = Join-Path $shots "$Name.png"
$env:DREAMORE_TIME = $Time
$env:DREAMORE_POSE = $Pose
$env:DREAMORE_FRAME = $Frame
if ($Splash) { $env:DREAMORE_SPLASH = $Splash } else { Remove-Item Env:DREAMORE_SPLASH -ErrorAction SilentlyContinue }
if ($Chat) { $env:DREAMORE_CHAT = $Chat } else { Remove-Item Env:DREAMORE_CHAT -ErrorAction SilentlyContinue }
Remove-Item Env:ELECTRON_RUN_AS_NODE -ErrorAction SilentlyContinue
$log = Join-Path $env:TEMP "dreamore_shot_$Name.txt"
. "$PSScriptRoot\quiet.ps1"; $q = Start-Quiet (Join-Path $root ("target\" + $(if ($Release) { "release" } else { "debug" }) + "\dreamore.exe")) $log; $q | Where-Object { $_ -is [string] }
Get-Content $log | Select-String -Pattern "ERROR|panic|SHOT FPS|GPU |SLOW" | Select-Object -First 20 | ForEach-Object { $_.Line.Substring(0, [Math]::Min(600, $_.Line.Length)) }
if (Test-Path $env:DREAMORE_SHOT) { "saved $env:DREAMORE_SHOT" } else { "NO SHOT" }
