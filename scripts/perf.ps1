# Замер кадра (большой мир, шаги 1 и 5). Пример:
#   powershell -File scripts\perf.ps1            # release, 1920x1080, без vsync
#   powershell -File scripts\perf.ps1 -Debug
# Для каждой точки: FPS на 140 кадрах, худший кадр, время от запуска до выхода, топ проходов GPU.
# Окно свёрнуто и фокус не забирает. Итог пишется в shots\perf.txt.
param([switch]$Debug, [string]$Size = "1920x1080", [string[]]$Only = @())
$root = Split-Path -Parent $PSScriptRoot
$exe = Join-Path $root ("target\" + ($(if ($Debug) { "debug" } else { "release" })) + "\dreamore.exe")
$shots = Join-Path $root "shots"
New-Item -ItemType Directory -Force $shots | Out-Null
$out = Join-Path $shots "perf.txt"
$points = @(
    @("camp",  "0,20,-20,0,-10"),
    @("beach", "0,19,-45,0,-12"),
    @("top",   "0,55,0,0,-30"),
    @("edge",  "0,30,-200,180,-5"),
    @("under", "19,12,46,0,10"),     # дно ~8,9 м при зерне 12345 (точка из CLAUDE.md — для зерна 0)
    @("arch",  "600,24,600,90,-8"),
    @("land",  "1450,40,300,0,-10"),
    @("dunes", "1850,60,0,0,-10"),
    @("wall",  "1990,90,0,-90,-10"),
    @("amber", "0,45,-1430,0,-8"),    # Янтарный Лес (с 2026-11-29 сторона леса случайная: точку брать из /locate biome amber_forest)
    @("mine1", "3,-16.4,-17,0,-5"),   # шахта: зал лифта на этажах 1, 3, 5 (пол y = -18 - 16*(f-1))
    @("mine3", "3,-48.4,-17,0,-5"),
    @("mine5", "3,-80.4,-17,0,-5")
)
if ($Only.Count) { $points = @($points | Where-Object { $Only -contains $_[0] }) }
Remove-Item Env:ELECTRON_RUN_AS_NODE -ErrorAction SilentlyContinue
$env:BEVY_ASSET_ROOT = $root
$env:DREAMORE_TIME = "600"
$env:DREAMORE_FRAME = "400"
$env:DREAMORE_NOVSYNC = "1"
$env:DREAMORE_GPU = "1"
$env:DREAMORE_WINDOW_SIZE = $Size
$env:DREAMORE_SEED = "12345"
"perf $(Get-Date -Format s) exe=$exe size=$Size" | Out-File $out -Encoding utf8
foreach ($p in $points) {
    $name = $p[0]
    $env:DREAMORE_SHOT = Join-Path $shots "perf_$name.png"
    $env:DREAMORE_POSE = $p[1]
    $log = Join-Path $env:TEMP "dreamore_perf_$name.txt"
    $t = [Diagnostics.Stopwatch]::StartNew()
    . "$PSScriptRoot\quiet.ps1"; $q = Start-Quiet $exe $log; $q | Where-Object { $_ -is [string] }
    $t.Stop()
    $lines = Get-Content $log; $q | Where-Object { $_ -is [string] }
    $fps = ($lines | Select-String "SHOT FPS" | Select-Object -Last 1).Line -replace '.*SHOT FPS', 'FPS'
    $slow = ($lines | Select-String "SLOW frame").Count
    $gpu = $lines | Select-String "GPU " | Select-Object -First 5 | ForEach-Object { "    " + ($_.Line -replace '.*GPU ', '') }
    $err = $lines | Select-String "ERROR|panic" | Select-Object -First 3 | ForEach-Object { "    ! " + $_.Line }
    $row = "$name : $fps, slow frames $slow, run $([Math]::Round($t.Elapsed.TotalSeconds,1)) s"
    $row
    @($row) + $gpu + $err | Out-File $out -Append -Encoding utf8
}
"saved $out"
