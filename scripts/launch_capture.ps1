# Обычный запуск игры (окно видно, берёт фокус — только с разрешения пользователя) и съёмка окна
# с экрана первые секунды: ловит мусор Windows до первого кадра, которого нет в кадрах самой игры.
# powershell -File scripts\launch_capture.ps1 -Name a -Data <копия сохранений> [-Secs 5]
param([Parameter(Mandatory = $true)][string]$Name, [string]$Data = "", [int]$Secs = 5, [string]$Exe = "release")
$root = Split-Path -Parent $PSScriptRoot
$dir = Join-Path $root "shots\launch_$Name"
Remove-Item -Recurse -Force $dir -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force $dir | Out-Null
Add-Type -ReferencedAssemblies System.Drawing -TypeDefinition @'
using System; using System.Collections.Generic; using System.Diagnostics; using System.Drawing;
using System.Runtime.InteropServices;
public static class Cap {
    [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc f, IntPtr p);
    delegate bool EnumProc(IntPtr h, IntPtr p);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] static extern bool GetClientRect(IntPtr h, out RECT r);
    [DllImport("user32.dll")] static extern bool ClientToScreen(IntPtr h, ref POINT p);
    [StructLayout(LayoutKind.Sequential)] struct RECT { public int L, T, R, B; }
    [StructLayout(LayoutKind.Sequential)] struct POINT { public int X, Y; }
    static IntPtr Find(int pid) {
        IntPtr found = IntPtr.Zero;
        EnumWindows((h, p) => { uint q; GetWindowThreadProcessId(h, out q);
            RECT r; if (q == pid && IsWindowVisible(h) && GetClientRect(h, out r) && r.R > 200) { found = h; return false; } return true; }, IntPtr.Zero);
        return found;
    }
    public static int Run(Process proc, string dir, int secs) {
        var sw = Stopwatch.StartNew(); var shots = new List<Tuple<long, Bitmap>>();
        while (sw.ElapsedMilliseconds < secs * 1000 && !proc.HasExited) {
            IntPtr h = Find(proc.Id);
            if (h == IntPtr.Zero) { System.Threading.Thread.Sleep(2); continue; }
            RECT r; GetClientRect(h, out r); POINT p = new POINT(); ClientToScreen(h, ref p);
            int w = r.R, hh = r.B; if (w < 10 || hh < 10) continue;
            var full = new Bitmap(w, hh);
            using (var g = Graphics.FromImage(full)) g.CopyFromScreen(p.X, p.Y, 0, 0, new Size(w, hh));
            var small = new Bitmap(full, new Size(w / 2, hh / 2)); full.Dispose();
            shots.Add(Tuple.Create(sw.ElapsedMilliseconds, small));
        }
        int i = 0;
        foreach (var s in shots) { s.Item2.Save(System.IO.Path.Combine(dir, String.Format("c{0:D4}_{1:D5}.png", i++, s.Item1))); s.Item2.Dispose(); }
        return shots.Count;
    }
}
'@
$env:BEVY_ASSET_ROOT = $root
if ($Data) { $env:DREAMORE_DATA = $Data }
foreach ($v in "DREAMORE_SHOT","DREAMORE_FILM","DREAMORE_NO_INTRO","ELECTRON_RUN_AS_NODE") { Remove-Item "Env:$v" -ErrorAction SilentlyContinue }
$p = Start-Process -FilePath (Join-Path $root "target\$Exe\dreamore.exe") -WorkingDirectory $root -PassThru
$n = [Cap]::Run($p, $dir, $Secs)
Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue
"frames: $n"
