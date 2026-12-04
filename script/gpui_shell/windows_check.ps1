# Drives the GPUI shell on Windows for checks (docs/gpui-shell.md): starts it in the signed-in user's desktop
# session from an SSH session, captures its window, and sends it clicks, keys and text without bringing it to the
# front. Run over `ssh win`:
#   powershell -File windows_check.ps1 start <exe> [arg]    start the shell in the desktop session
#   powershell -File windows_check.ps1 shot <png>          capture the shell's window (PrintWindow)
#   powershell -File windows_check.ps1 click <x> <y>       left click at window pixels
#   powershell -File windows_check.ps1 text <text>         type text into the focused element (WM_CHAR)
#   powershell -File windows_check.ps1 key <vk> [ctrl]     press a virtual key, with Ctrl when asked
#   powershell -File windows_check.ps1 stop                end the shell
param([string]$Action, [string]$A1, [string]$A2, [string]$A3)
$ErrorActionPreference = "Stop"
$ProcessName = "openarc"

Add-Type -ReferencedAssemblies System.Drawing @"
using System;
using System.Drawing;
using System.Drawing.Imaging;
using System.Runtime.InteropServices;
public static class ShellWindow {
  [DllImport("user32.dll")] static extern bool PrintWindow(IntPtr hwnd, IntPtr hdc, uint flags);
  [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr hwnd, out RECT rect);
  [DllImport("user32.dll")] static extern bool GetClientRect(IntPtr hwnd, out RECT rect);
  [DllImport("user32.dll")] static extern bool ClientToScreen(IntPtr hwnd, ref POINT point);
  [DllImport("user32.dll")] static extern IntPtr ChildWindowFromPointEx(IntPtr parent, POINT point, uint flags);
  [DllImport("user32.dll")] static extern bool ScreenToClient(IntPtr hwnd, ref POINT point);
  [DllImport("user32.dll")] static extern IntPtr PostMessage(IntPtr hwnd, uint msg, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] static extern IntPtr GetWindow(IntPtr hwnd, uint cmd);
  [DllImport("user32.dll")] static extern IntPtr WindowFromPoint(POINT point);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr hwnd);
  [DllImport("user32.dll")] static extern IntPtr GetFocus();
  [DllImport("user32.dll")] static extern bool AttachThreadInput(uint a, uint b, bool attach);
  [DllImport("kernel32.dll")] static extern uint GetCurrentThreadId();
  [DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr value);
  public struct RECT { public int Left, Top, Right, Bottom; }
  public struct POINT { public int X, Y; }

  public static void Capture(IntPtr hwnd, string path) {
    RECT r; GetWindowRect(hwnd, out r);
    using (var bitmap = new Bitmap(r.Right - r.Left, r.Bottom - r.Top)) {
      using (var g = Graphics.FromImage(bitmap)) {
        IntPtr hdc = g.GetHdc();
        PrintWindow(hwnd, hdc, 2);  // PW_RENDERFULLCONTENT: DirectComposition content too
        g.ReleaseHdc(hdc);
      }
      bitmap.Save(path, ImageFormat.Png);
    }
  }

  // The deepest window of the shell at a point of the top-level window, so page windows get their input.
  static IntPtr Target(IntPtr hwnd, ref POINT point) {
    IntPtr current = hwnd;
    while (true) {
      IntPtr child = ChildWindowFromPointEx(current, point, 1 | 4);  // skip invisible, transparent
      if (child == IntPtr.Zero || child == current) return current;
      POINT screen = point; ClientToScreen(current, ref screen);
      POINT local = screen; ScreenToClient(child, ref local);
      point = local; current = child;
    }
  }

  public static void Click(IntPtr hwnd, int x, int y) {
    POINT point = new POINT { X = x, Y = y };
    IntPtr target = Target(hwnd, ref point);
    IntPtr l = (IntPtr)((point.Y << 16) | (point.X & 0xffff));
    PostMessage(target, 0x0200, IntPtr.Zero, l);  // WM_MOUSEMOVE
    PostMessage(target, 0x0201, (IntPtr)1, l);    // WM_LBUTTONDOWN
    PostMessage(target, 0x0202, IntPtr.Zero, l);  // WM_LBUTTONUP
  }

  // The window with keyboard focus in the shell's thread.
  public static IntPtr Focused(IntPtr hwnd) {
    uint pid; uint thread = GetWindowThreadProcessId(hwnd, out pid);
    uint mine = GetCurrentThreadId();
    AttachThreadInput(mine, thread, true);
    IntPtr focus = GetFocus();
    AttachThreadInput(mine, thread, false);
    return focus == IntPtr.Zero ? hwnd : focus;
  }

  public static void Text(IntPtr hwnd, string text) {
    IntPtr target = Focused(hwnd);
    foreach (char c in text) PostMessage(target, 0x0102, (IntPtr)c, (IntPtr)1);  // WM_CHAR
  }

  public static void Key(IntPtr hwnd, int vk, bool ctrl) {
    IntPtr target = Focused(hwnd);
    if (ctrl) PostMessage(target, 0x0100, (IntPtr)0x11, (IntPtr)1);
    PostMessage(target, 0x0100, (IntPtr)vk, (IntPtr)1);
    PostMessage(target, 0x0101, (IntPtr)vk, unchecked((IntPtr)0xC0000001));
    if (ctrl) PostMessage(target, 0x0101, (IntPtr)0x11, unchecked((IntPtr)0xC0000001));
  }
}
"@

# Windows of the desktop session are out of reach from an SSH session (session 0): there, an action that needs
# the shell's window runs again as a task in the signed-in user's session and its output comes back.
function Invoke-InDesktopSession {
  $result = Join-Path (Split-Path $PSCommandPath) "check-result.txt"
  Remove-Item $result -ErrorAction SilentlyContinue
  $arguments = (@($Action, $A1, $A2, $A3) | Where-Object { $_ } | ForEach-Object { '"' + $_ + '"' }) -join ' '
  $command = 'cmd /c powershell -NoProfile -WindowStyle Hidden -ExecutionPolicy Bypass -File "' + $PSCommandPath +
    '" ' + $arguments + ' > "' + $result + '" 2>&1'
  schtasks.exe /Create /TN OpenArcGPUIShellCheckAction /TR $command /SC ONCE /ST 23:59 /IT /RL LIMITED /F /RU $env:USERNAME | Out-Null
  schtasks.exe /Run /TN OpenArcGPUIShellCheckAction | Out-Null
  for ($i = 0; $i -lt 60; $i++) {
    Start-Sleep -Milliseconds 500
    if ((Test-Path $result) -and (Get-Content $result -ErrorAction SilentlyContinue)) { break }
  }
  schtasks.exe /Delete /TN OpenArcGPUIShellCheckAction /F | Out-Null
  if (Test-Path $result) { Get-Content $result }
}

if ($Action -in @("shot", "click", "text", "key") -and (Get-Process -Id $PID).SessionId -eq 0) {
  Invoke-InDesktopSession
  exit
}

# Window rectangles and click points in device pixels, as the shell works in them.
[ShellWindow]::SetProcessDpiAwarenessContext([IntPtr](-4)) | Out-Null

function Shell-Window {
  $process = Get-Process -Name $ProcessName -ErrorAction SilentlyContinue |
    Where-Object { $_.MainWindowHandle -ne 0 } | Select-Object -First 1
  if (-not $process) { throw "the shell has no window" }
  return $process.MainWindowHandle
}

switch ($Action) {
  "start" {
    # Started in the background, logging beside the executable; one more argument may follow.
    $log = Join-Path (Split-Path $A1) "openarc-shell.log"
    $arguments = "--no-activate --openarc-shell-log-file=$log $A2"
    # A task that runs only in the signed-in user's session shows its windows on that desktop.
    $command = '"' + $A1 + '" ' + $arguments
    schtasks.exe /Create /TN OpenArcGPUIShellCheck /TR $command /SC ONCE /ST 23:59 /IT /RL LIMITED /F /RU $env:USERNAME | Out-Null
    schtasks.exe /Run /TN OpenArcGPUIShellCheck | Out-Null
    "started"
  }
  "shot" { [ShellWindow]::Capture((Shell-Window), $A1); "saved $A1" }
  "click" { [ShellWindow]::Click((Shell-Window), [int]$A1, [int]$A2); "clicked" }
  "text" { [ShellWindow]::Text((Shell-Window), $A1); "typed" }
  "key" { [ShellWindow]::Key((Shell-Window), [int]$A1, $A2 -eq "ctrl"); "pressed" }
  "stop" {
    Get-Process -Name $ProcessName -ErrorAction SilentlyContinue | Stop-Process -Force
    schtasks.exe /Delete /TN OpenArcGPUIShellCheck /F 2>$null | Out-Null
    "stopped"
  }
  default { throw "unknown action $Action" }
}
