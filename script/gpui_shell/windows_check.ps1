# Drives the GPUI shell on Windows for checks (docs/gpui-shell.md): starts it in the signed-in user's desktop
# session from an SSH session, captures its window, and sends it clicks, keys and text without bringing it to the
# front. Run over `ssh win`:
#   powershell -File windows_check.ps1 start <exe> [arg]    start the shell in the desktop session
#   powershell -File windows_check.ps1 shot <png>          capture the shell's window (PrintWindow)
#   powershell -File windows_check.ps1 click <x> <y>       left click at window pixels
#   powershell -File windows_check.ps1 text <text>         type text into the focused element (WM_CHAR)
#   powershell -File windows_check.ps1 key <vk> [ctrl]     press a virtual key, with Ctrl when asked
#   powershell -File windows_check.ps1 wheel <x> <y> <n>   turn the wheel n notches at window pixels (negative: down)
#   powershell -File windows_check.ps1 close               close the shell's window, as its close button does
#   powershell -File windows_check.ps1 stop                end the shell
param([string]$Action, [string]$A1, [string]$A2, [string]$A3)
$ErrorActionPreference = "Stop"
# The shell's processes: openarc.exe, and on the Chrome engine chrome.exe from this folder's chrome-engine (never
# another Chrome on the machine).
function Shell-Processes {
  $folder = Split-Path $PSCommandPath
  Get-Process -Name openarc, chrome -ErrorAction SilentlyContinue |
    Where-Object { $_.Path -and $_.Path.StartsWith($folder, [StringComparison]::OrdinalIgnoreCase) }
}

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
  [DllImport("user32.dll")] static extern IntPtr SendMessage(IntPtr hwnd, uint msg, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] static extern IntPtr GetWindow(IntPtr hwnd, uint cmd);
  [DllImport("user32.dll")] static extern IntPtr WindowFromPoint(POINT point);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr hwnd);
  [DllImport("user32.dll")] static extern IntPtr GetFocus();
  [DllImport("user32.dll")] static extern bool AttachThreadInput(uint a, uint b, bool attach);
  [DllImport("kernel32.dll")] static extern uint GetCurrentThreadId();
  [DllImport("user32.dll")] static extern bool GetKeyboardState(byte[] state);
  [DllImport("user32.dll")] static extern bool SetKeyboardState(byte[] state);
  [DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr value);
  public struct RECT { public int Left, Top, Right, Bottom; }
  public struct POINT { public int X, Y; }

  delegate bool EnumProc(IntPtr hwnd, IntPtr data);
  [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc proc, IntPtr data);

  static Bitmap Print(IntPtr hwnd, out RECT r) {
    GetWindowRect(hwnd, out r);
    var bitmap = new Bitmap(Math.Max(1, r.Right - r.Left), Math.Max(1, r.Bottom - r.Top));
    using (var g = Graphics.FromImage(bitmap)) {
      IntPtr hdc = g.GetHdc();
      PrintWindow(hwnd, hdc, 2);  // PW_RENDERFULLCONTENT: DirectComposition content too
      g.ReleaseHdc(hdc);
    }
    return bitmap;
  }

  // The shell's window and, on top, its other visible windows (pop-ups) where they are. Only the shell's own
  // windows are drawn, never what else is on the screen.
  public static void Capture(IntPtr hwnd, string path) {
    uint pid; GetWindowThreadProcessId(hwnd, out pid);
    var others = new System.Collections.Generic.List<IntPtr>();
    EnumWindows((window, data) => {
      uint owner; GetWindowThreadProcessId(window, out owner);
      if (owner == pid && window != hwnd && IsWindowVisible(window)) others.Add(window);
      return true;
    }, IntPtr.Zero);
    others.Reverse();  // bottom first
    RECT main;
    using (var bitmap = Print(hwnd, out main)) {
      using (var g = Graphics.FromImage(bitmap)) {
        foreach (var window in others) {
          RECT r;
          using (var popup = Print(window, out r)) {
            g.DrawImage(popup, r.Left - main.Left, r.Top - main.Top);
          }
        }
      }
      bitmap.Save(path, ImageFormat.Png);
    }
  }

  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr hwnd, System.Text.StringBuilder name, int size);

  // The shell's visible top-level windows, top first: handle, class, rectangle, owner.
  public static string List(IntPtr hwnd) {
    uint pid; GetWindowThreadProcessId(hwnd, out pid);
    var lines = new System.Text.StringBuilder();
    EnumWindows((window, data) => {
      uint owner; GetWindowThreadProcessId(window, out owner);
      if (owner == pid && IsWindowVisible(window)) {
        var name = new System.Text.StringBuilder(128); GetClassName(window, name, 128);
        RECT r; GetWindowRect(window, out r);
        lines.AppendFormat("{0} {1} {2},{3} {4}x{5} owner={6}\n", window, name, r.Left, r.Top, r.Right - r.Left,
          r.Bottom - r.Top, GetWindow(window, 4));
      }
      return true;
    }, IntPtr.Zero);
    return lines.ToString();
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

  // Wheel notches at window pixels, posted to the window under the point as the system does (negative scrolls
  // down).
  public static void Wheel(IntPtr hwnd, int x, int y, int notches) {
    POINT point = new POINT { X = x, Y = y };
    POINT screen = point; ClientToScreen(hwnd, ref screen);
    IntPtr target = Target(hwnd, ref point);
    IntPtr l = (IntPtr)((screen.Y << 16) | (screen.X & 0xffff));
    int step = notches < 0 ? -120 : 120;
    for (int i = 0; i < Math.Abs(notches); i++) {
      PostMessage(target, 0x020A, (IntPtr)(step << 16), l);  // WM_MOUSEWHEEL
      System.Threading.Thread.Sleep(30);
    }
  }

  public static void Click(IntPtr hwnd, int x, int y) {
    POINT point = new POINT { X = x, Y = y };
    IntPtr target = Target(hwnd, ref point);
    IntPtr l = (IntPtr)((point.Y << 16) | (point.X & 0xffff));
    // Sent, not posted: each press is handled before the next is made, as with a real mouse.
    SendMessage(target, 0x0200, IntPtr.Zero, l);  // WM_MOUSEMOVE
    SendMessage(target, 0x0201, (IntPtr)1, l);    // WM_LBUTTONDOWN
    System.Threading.Thread.Sleep(60);
    SendMessage(target, 0x0202, IntPtr.Zero, l);  // WM_LBUTTONUP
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

  // Posted keys leave the keyboard state the shell reads (GetKeyState) alone, so Ctrl is held down in the
  // shell's thread's state, shared through AttachThreadInput, until the keys were handled.
  public static void Key(IntPtr hwnd, int vk, bool ctrl) {
    IntPtr target = Focused(hwnd);
    uint pid; uint thread = GetWindowThreadProcessId(hwnd, out pid);
    uint mine = GetCurrentThreadId();
    byte[] state = new byte[256];
    if (ctrl) {
      AttachThreadInput(mine, thread, true);
      GetKeyboardState(state);
      state[0x11] = 0x80; state[0xA2] = 0x80;
      SetKeyboardState(state);
      PostMessage(target, 0x0100, (IntPtr)0x11, (IntPtr)1);
    }
    PostMessage(target, 0x0100, (IntPtr)vk, (IntPtr)1);
    PostMessage(target, 0x0101, (IntPtr)vk, unchecked((IntPtr)0xC0000001));
    if (ctrl) {
      PostMessage(target, 0x0101, (IntPtr)0x11, unchecked((IntPtr)0xC0000001));
      System.Threading.Thread.Sleep(500);
      state[0x11] = 0; state[0xA2] = 0;
      SetKeyboardState(state);
      AttachThreadInput(mine, thread, false);
    }
  }

  public static void Close(IntPtr hwnd) {
    PostMessage(hwnd, 0x0010, IntPtr.Zero, IntPtr.Zero);  // WM_CLOSE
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

if ($Action -in @("shot", "windows", "click", "text", "key", "close", "wheel") -and (Get-Process -Id $PID).SessionId -eq 0) {
  Invoke-InDesktopSession
  exit
}

# Window rectangles and click points in device pixels, as the shell works in them.
[ShellWindow]::SetProcessDpiAwarenessContext([IntPtr](-4)) | Out-Null

function Shell-Window {
  $process = Shell-Processes |
    Where-Object { $_.MainWindowHandle -ne 0 } | Select-Object -First 1
  if (-not $process) { throw "the shell has no window" }
  return $process.MainWindowHandle
}

switch ($Action) {
  "start" {
    # Started in the background, logging beside the executable; one more argument may follow.
    $log = Join-Path (Split-Path $A1) "openarc-shell.log"
    # One more argument may follow as arg:<argument>: PowerShell would take a bare --switch for a parameter.
    $extra = $A2 -replace '^arg:', ''
    $arguments = "--no-activate --openarc-shell-log=debug --openarc-shell-log-file=$log $extra"
    # A task that runs only in the signed-in user's session shows its windows on that desktop.
    $command = '"' + $A1 + '" ' + $arguments
    schtasks.exe /Create /TN OpenArcGPUIShellCheck /TR $command /SC ONCE /ST 23:59 /IT /RL LIMITED /F /RU $env:USERNAME | Out-Null
    schtasks.exe /Run /TN OpenArcGPUIShellCheck | Out-Null
    "started"
  }
  "shot" { [ShellWindow]::Capture((Shell-Window), $A1); "saved $A1" }
  "windows" { [ShellWindow]::List((Shell-Window)) }
  "click" { [ShellWindow]::Click((Shell-Window), [int]$A1, [int]$A2); "clicked" }
  "text" { [ShellWindow]::Text((Shell-Window), $A1); "typed" }
  "key" { [ShellWindow]::Key((Shell-Window), [int]$A1, $A2 -eq "ctrl"); "pressed" }
  "wheel" { [ShellWindow]::Wheel((Shell-Window), [int]$A1, [int]$A2, [int]$A3); "scrolled" }
  "close" { [ShellWindow]::Close((Shell-Window)); "closing" }
  "stop" {
    Shell-Processes | Stop-Process -Force
    schtasks.exe /Delete /TN OpenArcGPUIShellCheck /F 2>$null | Out-Null
    "stopped"
  }
  default { throw "unknown action $Action" }
}
