# Тихий запуск игры для проверок: окно создаётся свёрнутым и НЕ активным (SW_SHOWMINNOACTIVE),
# поэтому игра или программа, в которой сейчас человек, не теряет фокус (не вылетает Esc-меню).
# Start-Process -WindowStyle Minimized так не умеет: SW_SHOWMINIMIZED активирует окно.
# Использование (после dot-source):  . "$PSScriptRoot\quiet.ps1"; Start-Quiet $exe $log [$args]
# Возвращает код выхода. Если активное окно всё же сменилось — пишет "FOCUS STOLEN".
if (-not ("QuietLaunch" -as [type])) {
    Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class QuietLaunch {
    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    struct STARTUPINFO {
        public int cb; public string lpReserved; public string lpDesktop; public string lpTitle;
        public int dwX, dwY, dwXSize, dwYSize, dwXCountChars, dwYCountChars, dwFillAttribute, dwFlags;
        public short wShowWindow, cbReserved2; public IntPtr lpReserved2, hStdInput, hStdOutput, hStdError;
    }
    [StructLayout(LayoutKind.Sequential)]
    struct PROCESS_INFORMATION { public IntPtr hProcess, hThread; public int dwProcessId, dwThreadId; }
    [StructLayout(LayoutKind.Sequential)]
    struct SECURITY_ATTRIBUTES { public int nLength; public IntPtr lpSecurityDescriptor; public bool bInheritHandle; }
    [DllImport("kernel32.dll", SetLastError = true, CharSet = CharSet.Unicode)]
    static extern bool CreateProcess(string app, string cmd, IntPtr pa, IntPtr ta, bool inherit, uint flags,
        IntPtr env, string dir, ref STARTUPINFO si, out PROCESS_INFORMATION pi);
    [DllImport("kernel32.dll", SetLastError = true, CharSet = CharSet.Unicode)]
    static extern IntPtr CreateFile(string name, uint access, uint share, ref SECURITY_ATTRIBUTES sa, uint disp, uint attrs, IntPtr tmpl);
    [DllImport("kernel32.dll")] static extern uint WaitForSingleObject(IntPtr h, uint ms);
    [DllImport("kernel32.dll")] static extern bool GetExitCodeProcess(IntPtr h, out uint code);
    [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr h);
    [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
    public static bool Stolen;
    public static int Run(string exe, string args, string dir, string log) {
        var sa = new SECURITY_ATTRIBUTES { nLength = Marshal.SizeOf(typeof(SECURITY_ATTRIBUTES)), bInheritHandle = true };
        // GENERIC_WRITE, FILE_SHARE_READ, CREATE_ALWAYS
        IntPtr err = CreateFile(log, 0x40000000, 1, ref sa, 2, 0x80, IntPtr.Zero);
        var si = new STARTUPINFO();
        si.cb = Marshal.SizeOf(typeof(STARTUPINFO));
        si.dwFlags = 0x1 | 0x100;      // STARTF_USESHOWWINDOW | STARTF_USESTDHANDLES
        si.wShowWindow = 7;            // SW_SHOWMINNOACTIVE
        si.hStdError = err; si.hStdOutput = err;
        PROCESS_INFORMATION pi;
        IntPtr fg = GetForegroundWindow();
        Stolen = false;
        // CREATE_NO_WINDOW: даже консольная сборка не откроет окно консоли.
        if (!CreateProcess(exe, "\"" + exe + "\" " + args, IntPtr.Zero, IntPtr.Zero, true, 0x08000000, IntPtr.Zero, dir, ref si, out pi))
            throw new System.ComponentModel.Win32Exception(Marshal.GetLastWin32Error());
        while (WaitForSingleObject(pi.hProcess, 100) != 0) {
            IntPtr now = GetForegroundWindow();
            if (now != fg && now != IntPtr.Zero) {
                uint pid; GetWindowThreadProcessId(now, out pid);
                if (pid == pi.dwProcessId) Stolen = true;
            }
        }
        uint code; GetExitCodeProcess(pi.hProcess, out code);
        CloseHandle(pi.hProcess); CloseHandle(pi.hThread); CloseHandle(err);
        return (int)code;
    }
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
}
'@
}

function Start-Quiet([string]$Exe, [string]$Log, [string]$Arguments = "") {
    $code = [QuietLaunch]::Run($Exe, $Arguments, (Split-Path -Parent $PSScriptRoot), $Log)
    if ([QuietLaunch]::Stolen) { "FOCUS STOLEN: окно игры стало активным" }
    return $code
}
