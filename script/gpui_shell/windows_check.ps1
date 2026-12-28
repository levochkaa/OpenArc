# Drives the GPUI shell on Windows for checks (docs/gpui-shell.md): starts it in the signed-in user's desktop
# session from an SSH session, captures its window, and sends it clicks, keys and text without bringing it to the
# front. Run over `ssh win`:
#   powershell -File windows_check.ps1 start <exe> [arg:<arguments>]
#                                                          start the shell in the desktop session, with
#                                                          OPENARC_DATA_DIR, OPENARC_SHELL_CONTROL, the chat's
#                                                          OPENARC_CHAT_ROOT, OPENARC_CHAT_TOKEN_URL and
#                                                          OPENARC_MAX_OPENAI_URL, and the check's
#                                                          OPENARC_PARITY_AUTHENTICATION and
#                                                          OPENARC_PARITY_CLIPBOARD when set
#   powershell -File windows_check.ps1 shot <png>          capture the shell's window (PrintWindow)
#   powershell -File windows_check.ps1 screen-shot <png>   capture it as the screen shows it, DWM's composition and
#                                                          all: raised with its pop-ups over other windows for a
#                                                          moment without taking the focus, then put back; only
#                                                          while the user has been away for two minutes, and only
#                                                          if no other app's window stayed over it
#   powershell -File windows_check.ps1 click <x> <y>       left click at window pixels
#   powershell -File windows_check.ps1 rclick <x> <y>      right click at window pixels
#   powershell -File windows_check.ps1 drag <x,y> <x,y>    press at the first window pixel, move to the second while
#                                                          held, release there (to the window pressed, as captured)
#   powershell -File windows_check.ps1 move <x> <y>        move the pointer to window pixels (a posted move)
#   powershell -File windows_check.ps1 pointer <x> <y>     move the system's pointer there, the window raised over
#                                                          the others without the focus first: a page reports
#                                                          hovering only for the real pointer; only while the user
#                                                          has been away for two minutes
#   powershell -File windows_check.ps1 tree [<handle>]     the shell window's (or that window's) child windows: class,
#                                                          shown, frame, region
#   powershell -File windows_check.ps1 text <text>         type text into the focused element (WM_CHAR)
#   powershell -File windows_check.ps1 key <vk> [ctrl]     press a virtual key, with Ctrl when asked
#   powershell -File windows_check.ps1 real-input <x> <y> <vk> [ctrl+shift+alt]
#                                                          click at window pixels with the system's pointer, then
#                                                          press the key on the system's keyboard, with Ctrl when
#                                                          asked, the shell's window in front for them (a page's
#                                                          web view gets them as a person's), the pointer put back
#                                                          after; the window stays in front, since what the key opened
#                                                          (the command bar's pop-up) closes as the window leaves the
#                                                          front, and front-restore puts back the window that was in
#                                                          front; only while the user has been away for two minutes
#   powershell -File windows_check.ps1 real-click <x> <y> [right]
#                                                          click at window pixels with the system's pointer alone,
#                                                          the window raised over the others first: the system
#                                                          hit-tests the window for it, which a posted click skips
#                                                          (a caption area there starts a window move); the pointer
#                                                          stays; only while the user has been away for two minutes
#   powershell -File windows_check.ps1 adopt <seconds>     right after a command to the shell: input no older than
#                                                          this is the shell's own (it presses Alt to bring its
#                                                          window forward), so the person still counts as away
#   powershell -File windows_check.ps1 real-move <x> <y>   move the system's pointer there in steps, as a hand does
#   powershell -File windows_check.ps1 real-drag <x,y> <x,y>
#                                                          press the system's pointer at the first window pixel, move
#                                                          it to the second while held and release, as a hand drags
#   powershell -File windows_check.ps1 free-front          give the front to the taskbar when an app with
#                                                          administrator rights has it: Windows then drops the
#                                                          script's presses and keys; only while the user has been
#                                                          away for two minutes
#   powershell -File windows_check.ps1 front-restore       put back the window that was in front before real-input
#   powershell -File windows_check.ps1 wheel <x> <y> <n>   turn the wheel n notches at window pixels (negative: down)
#   powershell -File windows_check.ps1 wheel-delta <x> <y> =<delta> [sideways]
#                                                          turn it by delta 120ths of a notch, as a touchpad reports
#                                                          its scrolling (sideways: WM_MOUSEHWHEEL, positive right)
#   powershell -File windows_check.ps1 drag-in <x> <y> <text> [<link>]
#                                                          drag text (and a link, as a browser drags one) from a
#                                                          window of the script's onto window pixels with the system's
#                                                          pointer, through OLE; only while the user has been away
#                                                          for two minutes
#   powershell -File windows_check.ps1 ime-compose <x> <y> <vk,vk,...>
#                                                          click there with the system's pointer, switch the keyboard
#                                                          to the Korean input method in Hangul mode and type the
#                                                          keys, leaving the composition open; only while the user
#                                                          has been away for two minutes
#   powershell -File windows_check.ps1 ime-commit <vk>     press the key that ends the composition, then put the
#                                                          keyboard, the window in front and the pointer back
#   powershell -File windows_check.ps1 ime-restore         put them back if ime-compose left them changed
#   powershell -File windows_check.ps1 ime-inject <x> <y> <preedit> <committed>
#                                                          hand the Ladybird page window at window pixels a composition
#                                                          as an input method leaves it (base64 of UTF-8, none for none),
#                                                          through its host's test hook; no system input
#   powershell -File windows_check.ps1 emoji <x> <y> <png>  click there with the system's pointer, open the emoji
#                                                          panel (Win+.), capture the window with it into the PNG,
#                                                          insert its first emoji and close it; only while the user
#                                                          has been away for two minutes
#   powershell -File windows_check.ps1 pip-shot <png>      capture Picture in Picture's video window with the shell's
#                                                          controls over it, as the screen shows it
#   powershell -File windows_check.ps1 close               close the shell's window, as its close button does
#   powershell -File windows_check.ps1 all-windows         every top-level window of the shell's processes, shown
#                                                          or not: handle, visible, class, title
#   powershell -File windows_check.ps1 capture <handle> <png>
#                                                          capture one of the shell's windows by its handle, as
#                                                          PrintWindow draws it
#   powershell -File windows_check.ps1 backdrop [<type>]   the backdrop Windows has set behind the shell's window
#                                                          (DWM_SYSTEMBACKDROP_TYPE: 0 auto, 1 none, 2 Mica), after
#                                                          setting this one from outside, as another program can
#   powershell -File windows_check.ps1 processes           the shell's processes: id, name, command line
#   powershell -File windows_check.ps1 titled-capture <title> <png>
#                                                          capture the shell's window with this title (Settings, a
#                                                          dialog) as PrintWindow draws it
#   powershell -File windows_check.ps1 forget-credentials <prefix>
#                                                          takes the shell's sign-ins whose key starts with this
#                                                          out of the credential store (a check's own)
#   powershell -File windows_check.ps1 settle <still> <most> [<png>]
#                                                          wait until the shell's picture stays the same for so many
#                                                          milliseconds, for at most so many, and keep the last one
#   powershell -File windows_check.ps1 helper <token>      start `serve` in the desktop session, and print the port it
#                                                          answers on there: a run's actions go to it over one
#                                                          connection instead of a task and a PowerShell each
#   powershell -File windows_check.ps1 serve <token> <data folder>
#                                                          answer one connection from this machine that starts with
#                                                          the token, until it closes: a line {"action", "arguments"}
#                                                          gets a line {"output", "failed"}
#   powershell -File windows_check.ps1 idle                refuse a second session in this layout
#   powershell -File windows_check.ps1 stop [helper]       end the shell, and at a run's end its helper
#   powershell -File windows_check.ps1 refuse-firewall     close the firewall's question about this folder's engine
param([string]$Action, [string]$A1, [string]$A2, [string]$A3, [string]$A4)
$ErrorActionPreference = "Stop"
# The shell's processes: openarc.exe, on the Chrome engine chrome.exe from this folder's chrome-engine (never
# another Chrome on the machine), and on Ladybird its process and helpers from this folder's ladybird.
$folder = Split-Path $PSCommandPath
# A lane of a run plays in a copy of the layout, OpenArcGPUI-<number>, with tasks of its own.
$lane = if ((Split-Path $folder -Leaf) -match '^OpenArcGPUI(-[0-9]+)$') { $Matches[1] } else { "" }
$shellTask = "OpenArcGPUIShellCheck$lane"
$actionTask = "OpenArcGPUIShellCheckAction$lane"
$helperTask = "OpenArcGPUIShellCheckHelper$lane"
$helperPort = Join-Path $folder "check-helper.txt"
$receipt = Join-Path $folder "check-owner.txt"
# Here while the firewall has not asked about this folder's engine yet.
$firewallPending = Join-Path $folder "check-firewall.txt"
function Shell-Processes {
  # The test chat worker is the parent of the shell's "openarc mcp" child.
  $worker = '^' + [regex]::Escape("$folder\check-chat\ChatAgent\") + 'pi-[^\\]+\\pi\\pi\.exe$'
  Get-Process -Name openarc, chrome, pi -ErrorAction SilentlyContinue |
    Where-Object { $_.Path -in @("$folder\openarc.exe", "$folder\chrome-engine\chrome.exe") -or $_.Path -match $worker }
  Get-Process -ErrorAction SilentlyContinue |
    Where-Object { $_.Path -and $_.Path.StartsWith("$folder\ladybird\", [StringComparison]::OrdinalIgnoreCase) }
}

function Shell-Data {
  if (-not $env:OPENARC_DATA_DIR) { return Join-Path $folder "run-data" }
  $data = [IO.Path]::GetFullPath($env:OPENARC_DATA_DIR)
  if ((Split-Path $data) -ne $folder) { throw "expected a test data folder beside the shell" }
  return $data
}

# Whether the firewall has rules for this folder's engine: it writes them, blocking, as it puts its question up.
function Test-FirewallKnows {
  $rules = Get-Item "HKLM:\SYSTEM\CurrentControlSet\Services\SharedAccess\Parameters\FirewallPolicy\FirewallRules"
  foreach ($name in $rules.GetValueNames()) {
    if ("$($rules.GetValue($name))".IndexOf("|App=$folder\chrome-engine\chrome.exe|", [StringComparison]::OrdinalIgnoreCase) -ge 0) {
      return $true
    }
  }
  return $false
}

function Assert-Idle {
  if (@(Shell-Processes).Count) { throw "Windows shell layout is in use. Close that copy first." }
}

function Assert-Owner($processes, $record, $parents) {
  # openarc.exe waits for Chrome and its children. Neither a matching name nor a recycled PID proves ownership.
  if ($record.Count -ne 3 -or $record[2] -ne (Shell-Data)) { throw "not this check's data folder" }
  $known = @{}
  $times = @{}
  foreach ($process in $processes) {
    $start = $process.StartTime
    if ($null -eq $start) {
      # A helper can exit during the CIM query. Its PID alone never identifies a process to stop.
      if ($process.Id -ne [int]$record[0] -and $process.HasExited -eq $true) {
        throw "test child exited during ownership check"
      }
      throw "unverified process in this Windows layout"
    }
    $times[$process.Id] = $start.ToFileTimeUtc()
    if ($process.Path -eq "$folder\openarc.exe" -and $process.Id -eq [int]$record[0] -and
        $times[$process.Id] -eq [long]$record[1]) { $known[$process.Id] = $true }
  }
  do {
    $count = $known.Count
    foreach ($row in $parents) {
      $child = [int]$row.ProcessId
      $parent = [int]$row.ParentProcessId
      if ($known[$parent] -and $times[$child] -ge $times[$parent]) { $known[$child] = $true }
    }
  } while ($known.Count -gt $count)
  if ($known.Count -ne $processes.Count) { throw "unverified process in this Windows layout" }
}

function Owned-Processes {
  $remaining = @(Shell-Processes)
  if (-not $remaining.Count) { return }
  $record = @(Get-Content -LiteralPath $receipt)
  for ($attempt = 0; ; $attempt++) {
    $filter = ($remaining | ForEach-Object { "ProcessId=$($_.Id)" }) -join " OR "
    $parents = Get-CimInstance Win32_Process -Filter $filter -Property ProcessId, ParentProcessId
    try {
      Assert-Owner $remaining $record $parents
      return $remaining
    } catch {
      if ($_.FullyQualifiedErrorId -ne "test child exited during ownership check" -or $attempt -ge 2) { throw }
      # Discard both snapshots. Recheck the whole layout against the original launch receipt.
      $remaining = @(Shell-Processes)
      if (-not $remaining.Count) { return }
    }
  }
}

Add-Type -ReferencedAssemblies System.Drawing, System.Windows.Forms @"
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
  [DllImport("user32.dll")] static extern bool IsWindow(IntPtr hwnd);
  [DllImport("user32.dll")] static extern IntPtr GetAncestor(IntPtr hwnd, uint flags);
  [DllImport("user32.dll")] static extern IntPtr GetFocus();
  [DllImport("user32.dll")] static extern IntPtr GetActiveWindow();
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
    if (!GetWindowRect(hwnd, out r) || r.Right <= r.Left || r.Bottom <= r.Top)
      throw new InvalidOperationException("no window to capture");
    var bitmap = new Bitmap(r.Right - r.Left, r.Bottom - r.Top);
    try {
      using (var g = Graphics.FromImage(bitmap)) {
        IntPtr hdc = g.GetHdc();
        try {
          // PW_RENDERFULLCONTENT: DirectComposition content too.
          if (!PrintWindow(hwnd, hdc, 2)) throw new InvalidOperationException("PrintWindow failed");
        } finally { g.ReleaseHdc(hdc); }
      }
      return bitmap;
    } catch {
      bitmap.Dispose();
      throw;
    }
  }

  [DllImport("user32.dll")] static extern int GetWindowLongW(IntPtr hwnd, int index);

  // A sibling browser and pop-ups it owns stay out of this picture. A GPUI pop-up can be unowned:
  // its WS_EX_TOOLWINDOW distinguishes it from the browser's WS_EX_APPWINDOW (gpui_platform_windows/src/window.rs).
  static bool OtherBrowser(IntPtr window, IntPtr target) {
    var root = GetAncestor(window, 3);  // GA_ROOTOWNER
    if (root == target || root == IntPtr.Zero) return false;
    var name = new System.Text.StringBuilder(64); GetClassName(root, name, 64);
    return name.ToString() == "Zed::Window" && (GetWindowLongW(root, -20) & 0x40000) != 0;  // GWL_EXSTYLE, WS_EX_APPWINDOW
  }

  // The shell's window and its pop-ups, never what else is on the screen.
  public static void Capture(IntPtr hwnd, string path) {
    using (var bitmap = Picture(hwnd)) bitmap.Save(path, ImageFormat.Png);
  }

  static byte[] Pixels(Bitmap bitmap) {
    var data = bitmap.LockBits(new Rectangle(Point.Empty, bitmap.Size), ImageLockMode.ReadOnly, PixelFormat.Format32bppArgb);
    try {
      var bytes = new byte[data.Stride * data.Height];
      Marshal.Copy(data.Scan0, bytes, 0, bytes.Length);
      return bytes;
    } finally { bitmap.UnlockBits(data); }
  }

  [DllImport("msvcrt.dll", CallingConvention = CallingConvention.Cdecl)]
  static extern int memcmp(byte[] a, byte[] b, UIntPtr count);

  // Whether the picture stayed the same for `still` milliseconds within `most`; the last one goes to `path`.
  public static bool Settle(IntPtr hwnd, int still, int most, string path) {
    var clock = System.Diagnostics.Stopwatch.StartNew();
    long changed = 0;
    var picture = Picture(hwnd);
    try {
      var size = picture.Size;
      var pixels = Pixels(picture);
      while (clock.ElapsedMilliseconds - changed < still && clock.ElapsedMilliseconds < most) {
        System.Threading.Thread.Sleep(30);
        long looked = clock.ElapsedMilliseconds;
        var next = Picture(hwnd);
        picture.Dispose();
        picture = next;
        var latest = Pixels(picture);
        if (picture.Size != size || memcmp(latest, pixels, (UIntPtr)(ulong)pixels.Length) != 0) {
          size = picture.Size;
          pixels = latest;
          changed = looked;
        }
      }
      bool settled = clock.ElapsedMilliseconds - changed >= still;
      if (!string.IsNullOrEmpty(path)) picture.Save(path, ImageFormat.Png);
      return settled;
    } finally { picture.Dispose(); }
  }

  static void PrintOver(Graphics g, IntPtr window, RECT main) {
    RECT r;
    try {
      using (var picture = Print(window, out r)) g.DrawImage(picture, r.Left - main.Left, r.Top - main.Top);
    } catch (InvalidOperationException) {
      // A pop-up that closed or emptied since it was listed is not in the picture.
      if (IsWindowVisible(window) && GetWindowRect(window, out r) && r.Right > r.Left && r.Bottom > r.Top) throw;
    }
  }

  static Bitmap Picture(IntPtr hwnd) {
    uint pid; GetWindowThreadProcessId(hwnd, out pid);
    var others = new System.Collections.Generic.List<IntPtr>();
    EnumWindows((window, data) => {
      uint owner; GetWindowThreadProcessId(window, out owner);
      if (owner == pid && window != hwnd && IsWindowVisible(window) && !OtherBrowser(window, hwnd))
        others.Add(window);
      return true;
    }, IntPtr.Zero);
    others.Reverse();  // bottom first
    // Ladybird's pages are layered windows of its own process inside the shell's holders, which the shell's
    // picture leaves out: each goes over it where it is.
    var pages = new System.Collections.Generic.List<IntPtr>();
    EnumChildWindows(hwnd, (window, data) => {
      var name = new System.Text.StringBuilder(64); GetClassName(window, name, 64);
      if (name.ToString() == "OpenArcLadybirdPage" && IsWindowVisible(window)) pages.Add(window);
      return true;
    }, IntPtr.Zero);
    RECT main;
    var bitmap = Print(hwnd, out main);
    try {
      using (var g = Graphics.FromImage(bitmap)) {
        foreach (var page in pages) PrintOver(g, page, main);
        foreach (var window in others) PrintOver(g, window, main);
      }
      return bitmap;
    } catch {
      bitmap.Dispose();
      throw;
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

  static void QueueInput(IntPtr target, uint message, IntPtr w, IntPtr l) {
    if (PostMessage(target, message, w, l) == IntPtr.Zero)
      throw new InvalidOperationException("could not queue input");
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
      QueueInput(target, 0x020A, (IntPtr)(step << 16), l);  // WM_MOUSEWHEEL
      System.Threading.Thread.Sleep(30);
    }
  }

  // A touchpad's turn: delta 120ths of a notch at window pixels (negative scrolls down; sideways, positive scrolls
  // right).
  public static void WheelDelta(IntPtr hwnd, int x, int y, int delta, bool sideways) {
    POINT point = new POINT { X = x, Y = y };
    POINT screen = point; ClientToScreen(hwnd, ref screen);
    IntPtr target = Target(hwnd, ref point);
    IntPtr l = (IntPtr)((screen.Y << 16) | (screen.X & 0xffff));
    QueueInput(target, sideways ? 0x020Eu : 0x020Au, (IntPtr)(delta << 16), l);  // WM_MOUSEHWHEEL, WM_MOUSEWHEEL
  }

  // A GPUI overlay leaves a hole in the page holder. Its host must receive queued mouse messages:
  // route_native_view_message dispatches them to the overlay before the host's window procedure runs.
  static void Mouse(IntPtr target, uint msg, IntPtr buttons, IntPtr point) {
    var name = new System.Text.StringBuilder(64);
    if (GetClassName(target, name, name.Capacity) == 0)
      throw new InvalidOperationException("mouse target disappeared");
    if (name.ToString() == "Zed::NativeViewHost") {
      QueueInput(target, msg, buttons, point);
    } else {
      SendMessage(target, msg, buttons, point);
    }
  }

  public static void Click(IntPtr hwnd, int x, int y) {
    POINT point = new POINT { X = x, Y = y };
    IntPtr target = Target(hwnd, ref point);
    IntPtr l = (IntPtr)((point.Y << 16) | (point.X & 0xffff));
    Mouse(target, 0x0200, IntPtr.Zero, l);  // WM_MOUSEMOVE
    Mouse(target, 0x0201, (IntPtr)1, l);    // WM_LBUTTONDOWN
    System.Threading.Thread.Sleep(60);
    Mouse(target, 0x0202, IntPtr.Zero, l);  // WM_LBUTTONUP
  }

  [DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr parent, EnumProc proc, IntPtr data);
  [DllImport("user32.dll")] static extern IntPtr GetParent(IntPtr hwnd);
  [DllImport("user32.dll")] static extern int GetWindowRgnBox(IntPtr hwnd, out RECT r);

  // The shell window's child windows, depth first: handle, parent, class, visible, rectangle, region box.
  public static string Tree(IntPtr hwnd) {
    var lines = new System.Text.StringBuilder();
    EnumChildWindows(hwnd, (window, data) => {
      var name = new System.Text.StringBuilder(128); GetClassName(window, name, 128);
      RECT r; GetWindowRect(window, out r);
      RECT box; int region = GetWindowRgnBox(window, out box);
      lines.AppendFormat("{0} parent={1} {2} {3} {4},{5} {6}x{7} region={8}:{9},{10},{11},{12}\n", window,
        GetParent(window), name, IsWindowVisible(window) ? "visible" : "hidden", r.Left, r.Top, r.Right - r.Left,
        r.Bottom - r.Top, region, box.Left, box.Top, box.Right, box.Bottom);
      return true;
    }, IntPtr.Zero);
    return lines.ToString();
  }

  // The window with the keyboard in the shell's thread, and the active one: handle and class each.
  public static string FocusedWindows(IntPtr hwnd) {
    IntPtr focus = Focused(hwnd);
    uint pid; uint thread = GetWindowThreadProcessId(hwnd, out pid);
    uint mine = GetCurrentThreadId();
    AttachThreadInput(mine, thread, true);
    IntPtr active = GetActiveWindow();
    AttachThreadInput(mine, thread, false);
    var a = new System.Text.StringBuilder(128); GetClassName(focus, a, 128);
    var b = new System.Text.StringBuilder(128); GetClassName(active, b, 128);
    return "focus=" + focus + " " + a + " active=" + active + " " + b;
  }

  public static void Move(IntPtr hwnd, int x, int y) {
    POINT point = new POINT { X = x, Y = y };
    IntPtr target = Target(hwnd, ref point);
    Mouse(target, 0x0200, IntPtr.Zero, (IntPtr)((point.Y << 16) | (point.X & 0xffff)));  // WM_MOUSEMOVE
  }

  [DllImport("user32.dll")] static extern bool SetCursorPos(int x, int y);

  // The system's pointer to window pixels, over the window raised to the top of the other windows (not topmost, not
  // active): the window under the pointer gets its moves as from a mouse, which a page needs to report hovering.
  public static string Pointer(IntPtr hwnd, int x, int y) {
    string busy = Busy();
    if (busy != null) return busy + "; not moving the pointer";
    uint idle = Idle();
    const uint keep = 0x0001 | 0x0002 | 0x0010;  // SWP_NOSIZE | SWP_NOMOVE | SWP_NOACTIVATE
    SetWindowPos(hwnd, (IntPtr)(-1), 0, 0, 0, 0, keep);
    SetWindowPos(hwnd, (IntPtr)(-2), 0, 0, 0, 0, keep);
    POINT point = new POINT { X = x - 4, Y = y - 4 };
    ClientToScreen(hwnd, ref point);
    // Two steps, so the page sees the pointer arrive and then move over the point.
    SetCursorPos(point.X, point.Y);
    System.Threading.Thread.Sleep(150);
    SetCursorPos(point.X + 4, point.Y + 4);
    Sent(idle);
    return "pointed";
  }

  // A press, moves while held and the release, all to the window pressed, which holds the mouse as a captured one.
  public static void Drag(IntPtr hwnd, int x1, int y1, int x2, int y2) {
    POINT point = new POINT { X = x1, Y = y1 };
    IntPtr target = Target(hwnd, ref point);
    POINT origin = new POINT { X = 0, Y = 0 }; ClientToScreen(target, ref origin);
    POINT top = new POINT { X = 0, Y = 0 }; ClientToScreen(hwnd, ref top);
    int dx = top.X - origin.X, dy = top.Y - origin.Y;
    Func<int, int, IntPtr> at = (x, y) => (IntPtr)(((y + dy) << 16) | ((x + dx) & 0xffff));
    Mouse(target, 0x0200, IntPtr.Zero, at(x1, y1));  // WM_MOUSEMOVE
    Mouse(target, 0x0201, (IntPtr)1, at(x1, y1));    // WM_LBUTTONDOWN
    for (int i = 1; i <= 8; i++) {
      System.Threading.Thread.Sleep(40);
      Mouse(target, 0x0200, (IntPtr)1, at(x1 + (x2 - x1) * i / 8, y1 + (y2 - y1) * i / 8));  // MK_LBUTTON
    }
    System.Threading.Thread.Sleep(100);
    Mouse(target, 0x0202, IntPtr.Zero, at(x2, y2));  // WM_LBUTTONUP
  }

  public static void RightClick(IntPtr hwnd, int x, int y) {
    POINT point = new POINT { X = x, Y = y };
    IntPtr target = Target(hwnd, ref point);
    IntPtr l = (IntPtr)((point.Y << 16) | (point.X & 0xffff));
    Mouse(target, 0x0200, IntPtr.Zero, l);  // WM_MOUSEMOVE
    Mouse(target, 0x0204, (IntPtr)2, l);    // WM_RBUTTONDOWN
    System.Threading.Thread.Sleep(60);
    Mouse(target, 0x0205, IntPtr.Zero, l);  // WM_RBUTTONUP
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
    foreach (char c in text) QueueInput(target, 0x0102, (IntPtr)c, (IntPtr)1);  // WM_CHAR
  }

  // Posted keys leave the keyboard state the shell reads (GetKeyState) alone, so Ctrl is held down in the
  // shell's thread's state, shared through AttachThreadInput, until the keys were handled.
  // The modifiers' virtual keys (generic, left) for "ctrl+shift+alt" in any order.
  static int[][] ModifierKeys(string modifiers) {
    var keys = new System.Collections.Generic.List<int[]>();
    foreach (string name in (modifiers ?? "").Split('+')) {
      if (name == "ctrl") keys.Add(new[] { 0x11, 0xA2 });
      else if (name == "shift") keys.Add(new[] { 0x10, 0xA0 });
      else if (name == "alt") keys.Add(new[] { 0x12, 0xA4 });
    }
    return keys.ToArray();
  }

  public static void Key(IntPtr hwnd, int vk, string modifiers) {
    IntPtr target = Focused(hwnd);
    uint pid; uint thread = GetWindowThreadProcessId(hwnd, out pid);
    uint mine = GetCurrentThreadId();
    byte[] state = new byte[256];
    int[][] held = ModifierKeys(modifiers);
    bool alt = Array.Exists(held, key => key[0] == 0x12);
    // With Alt the system's keys: WM_SYSKEYDOWN and the context bit.
    uint down = alt ? 0x0104u : 0x0100u, up = alt ? 0x0105u : 0x0101u;
    long context = alt ? 0x20000000L : 0;
    if (held.Length > 0 && !AttachThreadInput(mine, thread, true))
      throw new InvalidOperationException("could not share keyboard state");
    bool changed = false;
    try {
      if (held.Length > 0) {
        if (!GetKeyboardState(state)) throw new InvalidOperationException("could not read keyboard state");
        var pressed = (byte[])state.Clone();
        foreach (int[] key in held) { pressed[key[0]] = 0x80; pressed[key[1]] = 0x80; }
        if (!SetKeyboardState(pressed)) throw new InvalidOperationException("could not hold modifiers");
        changed = true;
        foreach (int[] key in held) QueueInput(target, down, (IntPtr)key[0], (IntPtr)(1 | context));
      }
      QueueInput(target, down, (IntPtr)vk, (IntPtr)(1 | context));
      QueueInput(target, up, (IntPtr)vk, unchecked((IntPtr)(0xC0000001L | context)));
      foreach (int[] key in held) QueueInput(target, up, (IntPtr)key[0], unchecked((IntPtr)(0xC0000001L | context)));
      if (changed) System.Threading.Thread.Sleep(500);
    } finally {
      if (changed) SetKeyboardState(state);
      if (held.Length > 0) AttachThreadInput(mine, thread, false);
    }
  }

  [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] static extern bool SetForegroundWindow(IntPtr hwnd);
  [DllImport("user32.dll")] static extern uint MapVirtualKey(uint code, uint mapType);
  [DllImport("user32.dll")] static extern void keybd_event(byte vk, byte scan, uint flags, UIntPtr extra);

  [DllImport("user32.dll")] static extern void mouse_event(uint flags, int dx, int dy, uint data, UIntPtr extra);
  [DllImport("user32.dll")] static extern bool GetCursorPos(out POINT point);

  // A click of the system's pointer and a key of its keyboard, as a person's: they go to the window under the pointer
  // and then to the window with the keyboard, a page's web view in its own process too, which posted input misses.
  public static string RealInput(IntPtr hwnd, int x, int y, int vk, string modifiers, string state) {
    int[][] held = ModifierKeys(modifiers);
    string busy = Busy();
    if (busy != null) return busy + "; not pressing";
    uint idle = Idle();
    IntPtr before = GetForegroundWindow();
    // The window that was in front before the first real-input since the last front-restore.
    if (before != hwnd && !System.IO.File.Exists(state)) System.IO.File.WriteAllText(state, before.ToInt64().ToString());
    POINT cursor; GetCursorPos(out cursor);
    Front(hwnd);
    System.Threading.Thread.Sleep(300);
    POINT point = new POINT { X = x, Y = y };
    ClientToScreen(hwnd, ref point);
    if (GetForegroundWindow() != hwnd) {
      // Windows can refuse the front even after Alt: raised over the others without the focus, the window takes it
      // from the click itself, made only where the point is the shell's (never on another app's window).
      const uint keep = 0x0001 | 0x0002 | 0x0010;  // SWP_NOSIZE | SWP_NOMOVE | SWP_NOACTIVATE
      SetWindowPos(hwnd, (IntPtr)(-1), 0, 0, 0, 0, keep);
      SetWindowPos(hwnd, (IntPtr)(-2), 0, 0, 0, 0, keep);
      System.Threading.Thread.Sleep(200);
      if (GetAncestor(WindowFromPoint(point), 2) != hwnd)  // GA_ROOT
        return "the shell's window did not come to the front (" + Describe(GetForegroundWindow()) + " is)";
    }
    SetCursorPos(point.X, point.Y);
    System.Threading.Thread.Sleep(100);
    mouse_event(0x0002, 0, 0, 0, UIntPtr.Zero);  // MOUSEEVENTF_LEFTDOWN
    System.Threading.Thread.Sleep(60);
    mouse_event(0x0004, 0, 0, 0, UIntPtr.Zero);  // MOUSEEVENTF_LEFTUP
    System.Threading.Thread.Sleep(800);
    if (GetForegroundWindow() != hwnd) {
      SetCursorPos(cursor.X, cursor.Y);
      return "the shell's window did not come to the front (" + Describe(GetForegroundWindow()) + " is)";
    }
    // Held as a person holds them: the modifiers down before the key and up a moment after it.
    foreach (int[] key in held) { keybd_event((byte)key[1], 0, 0, UIntPtr.Zero); System.Threading.Thread.Sleep(60); }
    // Arrows, Home, PageUp and PageDown are extended keys.
    uint extended = (vk >= 0x21 && vk <= 0x28) ? 1u : 0u;  // KEYEVENTF_EXTENDEDKEY
    // Chromium derives KeyboardEvent.code from the scan code even when the layout changes the character.
    byte scan = (byte)MapVirtualKey((uint)vk, 0);  // MAPVK_VK_TO_VSC
    keybd_event((byte)vk, scan, extended, UIntPtr.Zero);
    System.Threading.Thread.Sleep(80);
    keybd_event((byte)vk, scan, extended | 2, UIntPtr.Zero);  // KEYEVENTF_KEYUP
    if (held.Length > 0) System.Threading.Thread.Sleep(300);
    foreach (int[] key in held) keybd_event((byte)key[1], 0, 2, UIntPtr.Zero);
    System.Threading.Thread.Sleep(500);
    SetCursorPos(cursor.X, cursor.Y);
    Sent(idle);
    return "pressed";
  }

  // The browser window over the other apps' windows, then the shell's other shown windows (the welcome, Settings,
  // pop-ups no window owns) over it in their own order; nothing is activated or left topmost.
  static void RaiseAll(IntPtr hwnd) {
    const uint keep = 0x0001 | 0x0002 | 0x0010;  // SWP_NOSIZE | SWP_NOMOVE | SWP_NOACTIVATE
    uint pid; GetWindowThreadProcessId(hwnd, out pid);
    var others = new System.Collections.Generic.List<IntPtr>();
    EnumWindows((window, data) => {
      uint owner; GetWindowThreadProcessId(window, out owner);
      if (owner == pid && window != hwnd && IsWindowVisible(window)) others.Add(window);
      return true;
    }, IntPtr.Zero);
    others.Reverse();
    SetWindowPos(hwnd, (IntPtr)(-1), 0, 0, 0, 0, keep);
    SetWindowPos(hwnd, (IntPtr)(-2), 0, 0, 0, 0, keep);
    foreach (var window in others) {
      SetWindowPos(window, (IntPtr)(-1), 0, 0, 0, 0, keep);
      SetWindowPos(window, (IntPtr)(-2), 0, 0, 0, 0, keep);
    }
  }

  // A click of the system's pointer alone, as a person's: the system hit-tests the window for it (a caption area
  // starts a window move, a page's window takes it), which a posted click skips. The pointer stays there, so what
  // it hovers shows; `away` then moves it off the window.
  public static string RealClick(IntPtr hwnd, int x, int y, string button) {
    string busy = Busy();
    if (busy != null) return busy + "; not clicking";
    uint away = Idle();
    RaiseAll(hwnd);
    POINT point = new POINT { X = x, Y = y };
    ClientToScreen(hwnd, ref point);
    System.Threading.Thread.Sleep(150);
    // The shell's own windows only (a pop-up of its process counts), never another app's window.
    uint pid, owner;
    GetWindowThreadProcessId(hwnd, out pid);
    GetWindowThreadProcessId(WindowFromPoint(point), out owner);
    if (owner != pid) return "another app's window is at that point (" + Describe(WindowFromPoint(point)) + ")";
    MoveTo(point.X - 3, point.Y - 3);
    System.Threading.Thread.Sleep(120);
    MoveTo(point.X, point.Y);
    System.Threading.Thread.Sleep(150);
    bool right = button == "right";
    mouse_event(right ? 0x0008u : 0x0002u, 0, 0, 0, UIntPtr.Zero);  // MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_LEFTDOWN
    System.Threading.Thread.Sleep(70);
    mouse_event(right ? 0x0010u : 0x0004u, 0, 0, 0, UIntPtr.Zero);  // MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_LEFTUP
    System.Threading.Thread.Sleep(400);
    Sent(away);
    return "clicked";
  }

  [StructLayout(LayoutKind.Sequential)] struct TITLEBARINFOEX {
    public int Size; public RECT TitleBar;
    [MarshalAs(UnmanagedType.ByValArray, SizeConst = 6)] public int[] State;
    [MarshalAs(UnmanagedType.ByValArray, SizeConst = 6)] public RECT[] Rect;
  }
  [DllImport("user32.dll", EntryPoint = "SendMessageW")] static extern IntPtr SendTitleBarInfo(IntPtr hwnd, uint msg,
    IntPtr w, ref TITLEBARINFOEX info);

  [DllImport("user32.dll")] static extern uint GetDpiForWindow(IntPtr hwnd);

  // A click of the system's pointer on a shell window's close button: the system's, or the one the window draws in its
  // corner (`ui/caption.rs`), where the system still answers for a title bar of its own, outside the window.
  public static string RealCloseTitled(IntPtr main, IntPtr hwnd) {
    string busy = Busy();
    if (busy != null) return busy + "; not clicking";
    uint away = Idle();
    RaiseAll(main);
    System.Threading.Thread.Sleep(150);
    var info = new TITLEBARINFOEX();
    info.Size = Marshal.SizeOf(typeof(TITLEBARINFOEX));
    SendTitleBarInfo(hwnd, 0x033F, IntPtr.Zero, ref info);  // WM_GETTITLEBARINFOEX
    RECT close = info.Rect[5];
    if (close.Right <= close.Left || close.Bottom <= close.Top) return "the window has no close button";
    POINT point = new POINT { X = (close.Left + close.Right) / 2, Y = (close.Top + close.Bottom) / 2 };
    RECT window;
    GetWindowRect(hwnd, out window);
    bool drawn = point.Y < window.Top;
    if (drawn) {
      RECT client;
      GetClientRect(hwnd, out client);
      int scale = (int)GetDpiForWindow(hwnd);
      point = new POINT { X = client.Right - 23 * scale / 96, Y = 16 * scale / 96 };
      ClientToScreen(hwnd, ref point);
    }
    IntPtr under = GetAncestor(WindowFromPoint(point), 2);  // GA_ROOT
    if (under != hwnd) {
      return "another window is over its close button (" + Describe(under) + " at " + point.X + "," + point.Y + ")";
    }
    MoveTo(point.X - 3, point.Y + 3);
    System.Threading.Thread.Sleep(120);
    MoveTo(point.X, point.Y);
    System.Threading.Thread.Sleep(150);
    IntPtr place = (IntPtr)((point.Y << 16) | (point.X & 0xFFFF));
    if (drawn && SendMessage(hwnd, 0x0084, IntPtr.Zero, place) != (IntPtr)20) {  // WM_NCHITTEST, HTCLOSE
      return "the window draws no close button in its corner";
    }
    mouse_event(0x0002u, 0, 0, 0, UIntPtr.Zero);  // MOUSEEVENTF_LEFTDOWN
    System.Threading.Thread.Sleep(70);
    mouse_event(0x0004u, 0, 0, 0, UIntPtr.Zero);  // MOUSEEVENTF_LEFTUP
    System.Threading.Thread.Sleep(400);
    Sent(away);
    return "clicked";
  }

  // A press of the system's pointer at the first window pixel, the pointer moved to the second in steps while
  // held, and the release there, as a hand drags: the system hit-tests the press (a caption area moves the window).
  public static string RealDrag(IntPtr hwnd, int x1, int y1, int x2, int y2) {
    string busy = Busy();
    if (busy != null) return busy + "; not dragging";
    uint away = Idle();
    RaiseAll(hwnd);
    POINT from = new POINT { X = x1, Y = y1 }, to = new POINT { X = x2, Y = y2 };
    ClientToScreen(hwnd, ref from);
    ClientToScreen(hwnd, ref to);
    System.Threading.Thread.Sleep(150);
    uint pid, owner;
    GetWindowThreadProcessId(hwnd, out pid);
    GetWindowThreadProcessId(WindowFromPoint(from), out owner);
    if (owner != pid) return "another app's window is at that point (" + Describe(WindowFromPoint(from)) + ")";
    MoveTo(from.X - 3, from.Y - 3);
    System.Threading.Thread.Sleep(120);
    MoveTo(from.X, from.Y);
    System.Threading.Thread.Sleep(150);
    mouse_event(0x0002, 0, 0, 0, UIntPtr.Zero);  // MOUSEEVENTF_LEFTDOWN
    System.Threading.Thread.Sleep(120);
    for (int step = 1; step <= 16; step++) {
      MoveTo(from.X + (to.X - from.X) * step / 16, from.Y + (to.Y - from.Y) * step / 16);
      System.Threading.Thread.Sleep(30);
    }
    System.Threading.Thread.Sleep(150);
    mouse_event(0x0004, 0, 0, 0, UIntPtr.Zero);  // MOUSEEVENTF_LEFTUP
    System.Threading.Thread.Sleep(400);
    Sent(away);
    return "dragged";
  }

  // The system's pointer to window pixels in small steps, as a hand moves it, without a press.
  public static string RealMove(IntPtr hwnd, int x, int y) {
    string busy = Busy();
    if (busy != null) return busy + "; not moving the pointer";
    uint away = Idle();
    RaiseAll(hwnd);
    POINT point = new POINT { X = x, Y = y };
    ClientToScreen(hwnd, ref point);
    POINT from; GetCursorPos(out from);
    for (int step = 1; step <= 12; step++) {
      MoveTo(from.X + (point.X - from.X) * step / 12, from.Y + (point.Y - from.Y) * step / 12);
      System.Threading.Thread.Sleep(25);
    }
    System.Threading.Thread.Sleep(200);
    Sent(away);
    return "moved";
  }

  // A window's class and process, for a report.
  static string Describe(IntPtr window) {
    var name = new System.Text.StringBuilder(128);
    GetClassName(window, name, 128);
    uint pid; GetWindowThreadProcessId(window, out pid);
    string process = "?";
    try { process = System.Diagnostics.Process.GetProcessById((int)pid).ProcessName; } catch (Exception) {}
    return name + " of " + process;
  }

  // Puts back the window that was in front before real-input.
  public static string FrontRestore(IntPtr hwnd, string state) {
    if (!System.IO.File.Exists(state)) return "nothing to restore";
    var before = (IntPtr)long.Parse(System.IO.File.ReadAllText(state).Trim());
    System.IO.File.Delete(state);
    if (before == IntPtr.Zero || before == hwnd || !IsWindow(before)) return "nothing to restore";
    uint pid;
    uint front = GetWindowThreadProcessId(hwnd, out pid);
    uint mine = GetCurrentThreadId();
    AttachThreadInput(mine, front, true);
    SetForegroundWindow(before);
    AttachThreadInput(mine, front, false);
    return "restored";
  }

  // MARK: Input from other apps: drags through OLE and an input method's composition, with the system's pointer and
  // keyboard as a person's.

  [DllImport("user32.dll")] static extern IntPtr OpenInputDesktop(uint flags, bool inherit, uint access);
  [DllImport("user32.dll")] static extern bool CloseDesktop(IntPtr desktop);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern bool GetUserObjectInformation(IntPtr handle, int index,
    System.Text.StringBuilder info, int length, out int needed);

  [DllImport("kernel32.dll")] static extern IntPtr OpenProcess(uint access, bool inherit, uint pid);
  [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr handle);
  [DllImport("advapi32.dll")] static extern bool OpenProcessToken(IntPtr process, uint access, out IntPtr token);
  [DllImport("advapi32.dll")]
  static extern bool GetTokenInformation(IntPtr token, int kind, out int value, int size, out int needed);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr FindWindow(string name, string title);

  // Whether a window's app runs with administrator rights. While it is in front, Windows drops the pointer's presses
  // and the keys this script sends, and says nothing. An uninstaller's monitor can stay in front with no window shown.
  static bool Elevated(IntPtr window) {
    uint pid; GetWindowThreadProcessId(window, out pid);
    IntPtr process = OpenProcess(0x1000, false, pid), token;  // PROCESS_QUERY_LIMITED_INFORMATION
    if (process == IntPtr.Zero) return false;
    try {
      if (!OpenProcessToken(process, 0x0008, out token)) return false;  // TOKEN_QUERY
      int elevated, needed;
      bool known = GetTokenInformation(token, 20, out elevated, 4, out needed);  // TokenElevation
      CloseHandle(token);
      return known && elevated != 0;
    } finally { CloseHandle(process); }
  }

  // Gives the front to the taskbar when such an app has it, from a task with administrator rights: only such a one may.
  public static string FreeFront() {
    uint idle = Idle();
    if (idle < 120) return "the user is at the computer (" + idle + " s since input)";
    IntPtr front = GetForegroundWindow();
    if (!Elevated(front)) return "free";
    string app = Describe(front);
    keybd_event(0x12, 0, 0, UIntPtr.Zero);
    SetForegroundWindow(FindWindow("Shell_TrayWnd", null));
    keybd_event(0x12, 0, 2, UIntPtr.Zero);  // KEYEVENTF_KEYUP
    System.Threading.Thread.Sleep(300);
    Sent(idle);
    return (Elevated(GetForegroundWindow()) ? "still taken by " : "freed from ") + app;
  }

  // Why the system's pointer and keyboard are not the check's to use now: the person is at the computer, the screen is
  // locked (input goes to the lock screen) or an app with administrator rights is in front; null when they are.
  static string Busy() {
    IntPtr desktop = OpenInputDesktop(0, false, 0x0001);  // DESKTOP_READOBJECTS
    var name = new System.Text.StringBuilder(64);
    int needed;
    bool named = desktop != IntPtr.Zero && GetUserObjectInformation(desktop, 2, name, 128, out needed);  // UOI_NAME
    if (desktop != IntPtr.Zero) CloseDesktop(desktop);
    if (!named || name.ToString() != "Default") return "the screen is locked";
    uint idle = Idle();
    if (idle < 120) return "the user is at the computer (" + idle + " s since input)";
    IntPtr front = GetForegroundWindow();
    return Elevated(front) ? "an app with administrator rights is in front (" + Describe(front) + ")" : null;
  }

  static string OwnInput = System.IO.Path.Combine(System.IO.Path.GetTempPath(), "openarc-check-input.txt");

  // Seconds since the person's last input. The system counts what this script sends as input too, so the script
  // notes the time of its own (`Sent`), and while that is still the system's last input the person has sent none.
  public static uint Idle() {
    var input = new LASTINPUTINFO(); input.cbSize = 8; GetLastInputInfo(ref input);
    try {
      string[] own = System.IO.File.ReadAllText(OwnInput).Trim().Split(' ');
      if (own[0] == input.dwTime.ToString()) return uint.Parse(own[1]);
    } catch (Exception) {}
    return ((uint)Environment.TickCount - input.dwTime) / 1000;
  }

  // What the shell itself sends counts as input too (it presses Alt to bring a window of its own forward). Right
  // after a command the check gave the shell, input no older than `seconds` is taken for the shell's answer to it,
  // when the input before it was the check's own.
  public static string Adopt(int seconds) {
    var input = new LASTINPUTINFO(); input.cbSize = 8; GetLastInputInfo(ref input);
    uint age = ((uint)Environment.TickCount - input.dwTime) / 1000;
    try {
      string[] own = System.IO.File.ReadAllText(OwnInput).Trim().Split(' ');
      if (own[0] == input.dwTime.ToString()) return "own";
      uint since = ((uint)Environment.TickCount - uint.Parse(own[0])) / 1000;
      if (age <= (uint)seconds && since <= 600) { Sent(uint.Parse(own[1])); return "adopted"; }
    } catch (Exception) {}
    return "kept";
  }

  // Notes the system's last input as this script's own, with how long the person had been away before it.
  public static void Sent(uint idleBefore) {
    var input = new LASTINPUTINFO(); input.cbSize = 8; GetLastInputInfo(ref input);
    try { System.IO.File.WriteAllText(OwnInput, input.dwTime + " " + idleBefore); } catch (Exception) {}
  }

  static void MoveTo(int x, int y) {
    // Absolute moves, so the drag's loop sees the pointer move as a mouse moves it.
    int width = GetSystemMetrics(0), height = GetSystemMetrics(1);
    mouse_event(0x8001, (int)((x * 65535L) / Math.Max(1, width - 1)), (int)((y * 65535L) / Math.Max(1, height - 1)), 0,
      UIntPtr.Zero);  // MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE
  }

  [DllImport("user32.dll")] static extern int GetSystemMetrics(int index);

  static void Front(IntPtr hwnd) {
    IntPtr before = GetForegroundWindow();
    uint pid;
    uint front = GetWindowThreadProcessId(before, out pid);
    uint mine = GetCurrentThreadId();
    AttachThreadInput(mine, front, true);
    SetForegroundWindow(hwnd);
    AttachThreadInput(mine, front, false);
    if (GetForegroundWindow() == hwnd) return;
    // Windows refuses the front to a process that had no input since another app took it (an app of the person's
    // came forward meanwhile): a press of Alt counts as this one's, as GPUI's own activation does.
    keybd_event(0x12, 0, 0, UIntPtr.Zero);
    keybd_event(0x12, 0, 2, UIntPtr.Zero);  // KEYEVENTF_KEYUP
    SetForegroundWindow(hwnd);
  }

  // Text, and a link as a browser drags one, pressed on a small window of this script's and dropped at window pixels
  // of the shell.
  public static string DragIn(IntPtr hwnd, int x, int y, string text, string link) {
    string busy = Busy();
    if (busy != null) return busy + "; not dragging";
    IntPtr before = GetForegroundWindow();
    POINT cursor; GetCursorPos(out cursor);
    POINT target = new POINT { X = x, Y = y };
    ClientToScreen(hwnd, ref target);
    const uint keep = 0x0001 | 0x0002 | 0x0010;  // SWP_NOSIZE | SWP_NOMOVE | SWP_NOACTIVATE
    // The shell's window over the others where the drop lands, without the focus.
    SetWindowPos(hwnd, (IntPtr)(-1), 0, 0, 0, 0, keep);
    var data = new System.Windows.Forms.DataObject();
    data.SetData(System.Windows.Forms.DataFormats.UnicodeText, text);
    if (!string.IsNullOrEmpty(link)) {
      var bytes = System.Text.Encoding.Unicode.GetBytes(link + "\0");
      data.SetData("UniformResourceLocatorW", new System.IO.MemoryStream(bytes));
    }
    string result = "nothing dragged";
    var source = new System.Windows.Forms.Form();
    source.FormBorderStyle = System.Windows.Forms.FormBorderStyle.None;
    source.ShowInTaskbar = false;
    source.TopMost = true;
    source.StartPosition = System.Windows.Forms.FormStartPosition.Manual;
    source.Bounds = new Rectangle(Math.Max(0, target.X - 260), Math.Max(0, target.Y - 60), 80, 80);
    source.BackColor = Color.SteelBlue;
    var start = new POINT { X = source.Bounds.X + 40, Y = source.Bounds.Y + 40 };
    var watchdog = new System.Windows.Forms.Timer { Interval = 15000 };
    source.MouseDown += (sender, e) => {
      var mover = new System.Threading.Thread(() => {
        try {
          System.Threading.Thread.Sleep(250);
          for (int i = 1; i <= 16; i++) {
            MoveTo(start.X + (target.X - start.X) * i / 16, start.Y + (target.Y - start.Y) * i / 16);
            System.Threading.Thread.Sleep(40);
          }
          System.Threading.Thread.Sleep(400);
        } finally {
          mouse_event(0x0004, 0, 0, 0, UIntPtr.Zero);  // MOUSEEVENTF_LEFTUP
        }
      });
      mover.Start();
      watchdog.Stop();
      var effect = source.DoDragDrop(data, System.Windows.Forms.DragDropEffects.Copy | System.Windows.Forms.DragDropEffects.Link);
      mover.Join();
      result = "dropped " + effect;
      source.Close();
    };
    source.Shown += (sender, e) => {
      MoveTo(start.X, start.Y);
      System.Threading.Thread.Sleep(150);
      mouse_event(0x0002, 0, 0, 0, UIntPtr.Zero);  // MOUSEEVENTF_LEFTDOWN
    };
    // A drag that never starts lets the button go and ends.
    watchdog.Tick += (sender, e) => {
      watchdog.Stop();
      result = "the drag did not start";
      mouse_event(0x0004, 0, 0, 0, UIntPtr.Zero);  // MOUSEEVENTF_LEFTUP
      source.Close();
    };
    watchdog.Start();
    try {
      System.Windows.Forms.Application.Run(source);
    } finally {
      watchdog.Stop();
    }
    SetWindowPos(hwnd, (IntPtr)(-2), 0, 0, 0, 0, keep);
    SetWindowPos(hwnd, (IntPtr)1, 0, 0, 0, 0, keep);
    SetCursorPos(cursor.X, cursor.Y);
    if (before != IntPtr.Zero && before != hwnd) Front(before);
    return result;
  }

  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr LoadKeyboardLayout(string id, uint flags);
  [DllImport("user32.dll")] static extern bool UnloadKeyboardLayout(IntPtr hkl);
  [DllImport("user32.dll")] static extern IntPtr GetKeyboardLayout(uint thread);
  [DllImport("user32.dll")] static extern int GetKeyboardLayoutList(int count, IntPtr[] list);

  static void Key(byte vk) {
    keybd_event(vk, 0, 0, UIntPtr.Zero);
    System.Threading.Thread.Sleep(60);
    keybd_event(vk, 0, 2, UIntPtr.Zero);  // KEYEVENTF_KEYUP
    System.Threading.Thread.Sleep(120);
  }

  // Clicks at window pixels, switches the keyboard of the window clicked to the Korean input method in Hangul mode and
  // types the keys: the composition stays open. What it changed goes to `state` for ImeCommit and ImeRestore.
  public static string ImeCompose(IntPtr hwnd, int x, int y, string keys, string state) {
    string busy = Busy();
    if (busy != null) return busy + "; not typing";
    // The Korean keyboard alone types plain letters: the input method comes with the language added in Settings.
    if (Microsoft.Win32.Registry.CurrentUser.OpenSubKey(@"Control Panel\International\User Profile\ko") == null)
      return "the Korean input method is not installed (Settings, Time & language, Language & region: add Korean)";
    IntPtr before = GetForegroundWindow();
    POINT cursor; GetCursorPos(out cursor);
    uint pid;
    IntPtr layout = GetKeyboardLayout(GetWindowThreadProcessId(before, out pid));
    var loaded = new IntPtr[64];
    int count = GetKeyboardLayoutList(64, loaded);
    IntPtr korean = LoadKeyboardLayout("00000412", 0);
    bool had = false;
    for (int i = 0; i < count; i++) had |= loaded[i] == korean;
    System.IO.File.WriteAllText(state, string.Join(" ", new string[] { layout.ToInt64().ToString(), korean.ToInt64().ToString(),
      had ? "1" : "0", before.ToInt64().ToString(), cursor.X.ToString(), cursor.Y.ToString() }));
    Front(hwnd);
    System.Threading.Thread.Sleep(300);
    if (GetForegroundWindow() != hwnd) return "the shell's window did not come to the front; " + ImeRestore(hwnd, state);
    POINT point = new POINT { X = x, Y = y };
    ClientToScreen(hwnd, ref point);
    SetCursorPos(point.X, point.Y);
    System.Threading.Thread.Sleep(100);
    mouse_event(0x0002, 0, 0, 0, UIntPtr.Zero);  // MOUSEEVENTF_LEFTDOWN
    System.Threading.Thread.Sleep(60);
    mouse_event(0x0004, 0, 0, 0, UIntPtr.Zero);  // MOUSEEVENTF_LEFTUP
    System.Threading.Thread.Sleep(600);
    IntPtr focus = Focused(hwnd);
    PostMessage(focus, 0x0050, IntPtr.Zero, korean);  // WM_INPUTLANGCHANGEREQUEST
    System.Threading.Thread.Sleep(600);
    uint thread = GetWindowThreadProcessId(focus, out pid);
    if (GetKeyboardLayout(thread) != korean)
      return "the Korean input method did not come on (" + GetKeyboardLayout(thread) + "); " + ImeRestore(hwnd, state);
    Key(0x15);  // VK_HANGUL
    foreach (var key in keys.Split(',')) Key((byte)int.Parse(key));
    return "composing";
  }

  // Clicks at window pixels with the system's pointer, opens the emoji panel there (Win+.), captures the window as the
  // screen shows it with the panel at the caret into `png`, inserts the panel's first emoji (Return) and closes it,
  // then puts the pointer and the window in front back.
  public static string Emoji(IntPtr hwnd, int x, int y, string png) {
    string busy = Busy();
    if (busy != null) return busy + "; not typing";
    IntPtr before = GetForegroundWindow();
    POINT cursor; GetCursorPos(out cursor);
    Front(hwnd);
    System.Threading.Thread.Sleep(300);
    if (GetForegroundWindow() != hwnd) return "the shell's window did not come to the front (" + Describe(GetForegroundWindow()) + " is)";
    POINT point = new POINT { X = x, Y = y };
    ClientToScreen(hwnd, ref point);
    if (GetAncestor(WindowFromPoint(point), 2) != hwnd) return "the point is not the shell's window";  // GA_ROOT
    SetCursorPos(point.X, point.Y);
    System.Threading.Thread.Sleep(100);
    mouse_event(0x0002, 0, 0, 0, UIntPtr.Zero);  // MOUSEEVENTF_LEFTDOWN
    System.Threading.Thread.Sleep(60);
    mouse_event(0x0004, 0, 0, 0, UIntPtr.Zero);  // MOUSEEVENTF_LEFTUP
    System.Threading.Thread.Sleep(800);
    keybd_event(0x5B, 0, 0, UIntPtr.Zero);  // VK_LWIN
    System.Threading.Thread.Sleep(60);
    keybd_event(0xBE, 0, 0, UIntPtr.Zero);  // VK_OEM_PERIOD
    System.Threading.Thread.Sleep(60);
    keybd_event(0xBE, 0, 2, UIntPtr.Zero);
    keybd_event(0x5B, 0, 2, UIntPtr.Zero);
    System.Threading.Thread.Sleep(2000);
    RECT r; GetWindowRect(hwnd, out r);
    using (var bitmap = new Bitmap(r.Right - r.Left, r.Bottom - r.Top)) {
      using (var g = Graphics.FromImage(bitmap)) g.CopyFromScreen(r.Left, r.Top, 0, 0, bitmap.Size);
      bitmap.Save(png, ImageFormat.Png);
    }
    Key(0x0D);  // Return: the panel's selected emoji
    System.Threading.Thread.Sleep(500);
    Key(0x1B);  // Escape closes the panel if it stayed
    System.Threading.Thread.Sleep(300);
    SetCursorPos(cursor.X, cursor.Y);
    if (before != IntPtr.Zero && before != hwnd) Front(before);
    return "inserted";
  }

  [StructLayout(LayoutKind.Sequential)] struct COPYDATASTRUCT { public IntPtr dwData; public int cbData; public IntPtr lpData; }
  [DllImport("user32.dll", EntryPoint = "SendMessageTimeoutW")] static extern IntPtr SendCopyData(IntPtr hwnd, uint message,
    IntPtr wparam, ref COPYDATASTRUCT data, uint flags, uint timeout, out IntPtr result);

  // A composition handed to the Ladybird page window at window pixels as its input method would leave it (the
  // host's WM_COPYDATA test hook, OPENARC_LADYBIRD_TEST_INPUT): `preedit` marked, `committed` committed, each base64
  // of UTF-8. No system input: the page window gets the keyboard from a posted click first.
  public static string ImeInject(IntPtr hwnd, int x, int y, string preedit, string committed) {
    Click(hwnd, x, y);
    System.Threading.Thread.Sleep(400);
    POINT point = new POINT { X = x, Y = y };
    IntPtr target = Target(hwnd, ref point);
    Func<string, string> decode = text => text == "none" ? "" : System.Text.Encoding.UTF8.GetString(Convert.FromBase64String(text));
    string payload = decode(preedit) + "\0" + decode(committed);
    IntPtr buffer = Marshal.StringToHGlobalUni(payload);
    try {
      var data = new COPYDATASTRUCT { dwData = (IntPtr)0x4F41494D, cbData = payload.Length * 2, lpData = buffer };
      IntPtr answer;
      // WM_COPYDATA, given up after five seconds (SMTO_ABORTIFHUNG).
      if (SendCopyData(target, 0x004A, hwnd, ref data, 0x0002, 5000, out answer) == IntPtr.Zero)
        return "no answer from " + Describe(target) + " (" + Marshal.GetLastWin32Error() + ")";
      return answer != IntPtr.Zero ? "injected into " + Describe(target) : "refused by " + Describe(target);
    } finally {
      Marshal.FreeHGlobal(buffer);
    }
  }

  public static string ImeCommit(IntPtr hwnd, int vk, string state) {
    // Only into the composition ImeCompose opened: the key goes to whatever window is in front.
    if (!System.IO.File.Exists(state)) return "no composition open";
    Key((byte)vk);
    System.Threading.Thread.Sleep(300);
    return ImeRestore(hwnd, state);
  }

  public static string ImeRestore(IntPtr hwnd, string state) {
    if (!System.IO.File.Exists(state)) return "nothing to restore";
    var parts = System.IO.File.ReadAllText(state).Split(' ');
    System.IO.File.Delete(state);
    var layout = (IntPtr)long.Parse(parts[0]);
    var korean = (IntPtr)long.Parse(parts[1]);
    IntPtr focus = Focused(hwnd);
    PostMessage(focus, 0x0050, IntPtr.Zero, layout);  // WM_INPUTLANGCHANGEREQUEST
    System.Threading.Thread.Sleep(500);
    if (parts[2] == "0") UnloadKeyboardLayout(korean);
    SetCursorPos(int.Parse(parts[4]), int.Parse(parts[5]));
    var before = (IntPtr)long.Parse(parts[3]);
    if (before != IntPtr.Zero && before != hwnd) Front(before);
    uint pid;
    return "restored " + GetKeyboardLayout(GetWindowThreadProcessId(focus, out pid));
  }

  [DllImport("user32.dll")] static extern bool SetWindowPos(IntPtr hwnd, IntPtr after, int x, int y, int cx, int cy, uint flags);
  [StructLayout(LayoutKind.Sequential)] struct LASTINPUTINFO { public uint cbSize; public uint dwTime; }
  [DllImport("user32.dll")] static extern bool GetLastInputInfo(ref LASTINPUTINFO info);

  public static string ScreenCapture(IntPtr hwnd, string path) {
    uint idle = Idle();
    if (idle < 120) return "the user is at the computer (" + idle + " s since input); not raising the window";
    const uint keep = 0x0001 | 0x0002 | 0x0010;  // SWP_NOSIZE | SWP_NOMOVE | SWP_NOACTIVATE
    // The shell's other shown windows (pop-ups no window owns, as popovers), bottom first, go over it.
    uint pid; GetWindowThreadProcessId(hwnd, out pid);
    var others = new System.Collections.Generic.List<IntPtr>();
    EnumWindows((window, data) => {
      uint owner; GetWindowThreadProcessId(window, out owner);
      if (owner == pid && window != hwnd && IsWindowVisible(window)) others.Add(window);
      return true;
    }, IntPtr.Zero);
    others.Reverse();
    // Topmost takes the shell's owned pop-ups along; neither change activates anything.
    SetWindowPos(hwnd, (IntPtr)(-1), 0, 0, 0, 0, keep);
    foreach (var window in others) SetWindowPos(window, (IntPtr)(-1), 0, 0, 0, 0, keep);
    System.Threading.Thread.Sleep(500);
    RECT r; GetWindowRect(hwnd, out r);
    // The screen's picture holds whatever is on the screen there: a window that stayed over the shell's (the raise
    // refused, a window of a higher band) would be in it. Only the shell's own windows may be at its place.
    string covering = null;
    for (int row = 1; row < 5 && covering == null; row++) {
      for (int column = 1; column < 5 && covering == null; column++) {
        POINT point = new POINT { X = r.Left + (r.Right - r.Left) * column / 5, Y = r.Top + (r.Bottom - r.Top) * row / 5 };
        IntPtr top = GetAncestor(WindowFromPoint(point), 2);  // GA_ROOT
        uint owner; GetWindowThreadProcessId(top, out owner);
        if (top != hwnd && owner != pid) covering = Describe(top);
      }
    }
    using (var bitmap = new Bitmap(r.Right - r.Left, r.Bottom - r.Top)) {
      if (covering == null) {
        using (var g = Graphics.FromImage(bitmap)) {
          g.CopyFromScreen(r.Left, r.Top, 0, 0, bitmap.Size);
        }
      }
      foreach (var window in others) SetWindowPos(window, (IntPtr)(-2), 0, 0, 0, 0, keep);
      SetWindowPos(hwnd, (IntPtr)(-2), 0, 0, 0, 0, keep);
      // Back under the user's windows, the pop-ups still over the shell's window.
      foreach (var window in others) SetWindowPos(window, (IntPtr)1, 0, 0, 0, 0, keep);
      SetWindowPos(hwnd, (IntPtr)1, 0, 0, 0, 0, keep);
      if (covering != null) return "another app's window covers the shell's (" + covering + "); not capturing the screen";
      bitmap.Save(path, ImageFormat.Png);
    }
    return "saved " + path;
  }

  public static void Close(IntPtr hwnd) {
    PostMessage(hwnd, 0x0010, IntPtr.Zero, IntPtr.Zero);  // WM_CLOSE
  }

  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowText(IntPtr hwnd, System.Text.StringBuilder text, int size);

  [DllImport("advapi32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
  static extern bool CredEnumerate(string filter, uint flags, out int count, out IntPtr credentials);
  [DllImport("advapi32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
  static extern bool CredDelete(string target, uint type, uint flags);
  [DllImport("advapi32.dll")] static extern void CredFree(IntPtr buffer);

  // The optional namespace is the lowercase hex of "Profile " followed by a positive decimal ID.
  // Admit only the fixture suffix, even when the helper is invoked without windows_check.py.
  public static string Forget(string prefix) {
    if (!System.Text.RegularExpressions.Regex.IsMatch(prefix,
        @"\Aopenarc-password(?:\.profile-50726f66696c65203[1-9](?:3[0-9])*)?\.runtime-parity-check(-[0-9]+)?:\z"))
      throw new ArgumentException("Expected a parity-check sign-in prefix");
    string start = "zed:url=" + prefix;
    int count; IntPtr list;
    if (!CredEnumerate(start + "*", 0, out count, out list))
      return Marshal.GetLastWin32Error() == 1168 ? "none" : "failed";
    try {
      for (int i = 0; i < count; i++) {
        IntPtr credential = Marshal.ReadIntPtr(list, i * IntPtr.Size);
        // CREDENTIALW: Flags, Type (CRED_TYPE_GENERIC = 1), then TargetName.
        uint type = (uint)Marshal.ReadInt32(credential, 4);
        string target = Marshal.PtrToStringUni(Marshal.ReadIntPtr(credential, 8));
        if (type == 1 && target.StartsWith(start, StringComparison.Ordinal) && !CredDelete(target, type, 0))
          return "failed";
      }
      return "cleared";
    } finally { CredFree(list); }
  }

  // follow_window positions the GPUI controls over the Chrome client's pixels, excluding DWM's resize border.
  static Tuple<IntPtr, IntPtr, Rectangle> PipPair(uint[] pids) {
    var pairs = new System.Collections.Generic.List<Tuple<IntPtr, IntPtr, Rectangle>>();
    EnumWindows((window, data) => {
      IntPtr video = GetWindow(window, 4);  // GW_OWNER
      if (video == IntPtr.Zero || !IsWindowVisible(window) || !IsWindowVisible(video)) return true;
      uint owner, player;
      GetWindowThreadProcessId(window, out owner);
      GetWindowThreadProcessId(video, out player);
      if (Array.IndexOf(pids, owner) < 0 || Array.IndexOf(pids, player) < 0) return true;
      var name = new System.Text.StringBuilder(128);
      GetClassName(window, name, 128);
      if (name.ToString() != "Zed::Window") return true;
      GetClassName(video, name, 128);
      if (name.ToString() != "Chrome_WidgetWin_1") return true;
      RECT client;
      POINT origin = new POINT();
      if (GetClientRect(video, out client) && ClientToScreen(video, ref origin) && client.Right > 0 && client.Bottom > 0)
        pairs.Add(Tuple.Create(window, video, new Rectangle(origin.X, origin.Y, client.Right, client.Bottom)));
      return true;
    }, IntPtr.Zero);
    if (pairs.Count != 1) return null;
    var pair = pairs[0];
    if (!System.Windows.Forms.Screen.FromRectangle(pair.Item3).Bounds.Contains(pair.Item3)) return null;
    // EnumWindows visits topmost first. Stop on any intervening window, even one of the same process.
    bool controls = false, visible = false;
    EnumWindows((window, data) => {
      if (window == pair.Item1) { controls = true; return true; }
      if (window == pair.Item2) { visible = controls; return false; }
      if (!IsWindowVisible(window)) return true;
      RECT r;
      return GetWindowRect(window, out r) && !pair.Item3.IntersectsWith(Rectangle.FromLTRB(r.Left, r.Top, r.Right, r.Bottom));
    }, IntPtr.Zero);
    return visible ? pair : null;
  }

  public static string PipShot(uint[] pids, string path) {
    var pair = PipPair(pids);
    if (pair == null) return "none";
    using (var bitmap = new Bitmap(pair.Item3.Width, pair.Item3.Height))
    using (var bytes = new System.IO.MemoryStream())
    using (var hash = System.Security.Cryptography.SHA256.Create()) {
      using (var g = Graphics.FromImage(bitmap)) g.CopyFromScreen(pair.Item3.Location, Point.Empty, bitmap.Size);
      if (!pair.Equals(PipPair(pids))) return "none";
      bitmap.Save(bytes, ImageFormat.Png);
      byte[] png = bytes.ToArray();
      System.IO.File.WriteAllBytes(path, png);
      return "saved " + BitConverter.ToString(hash.ComputeHash(png)).Replace("-", "");
    }
  }

  // The browser window: the largest shown top-level window of these processes that no other window owns (an
  // extension's popup, for one, is a window of its own too).
  public static IntPtr Browser(uint[] pids) {
    IntPtr best = IntPtr.Zero; long area = 0;
    EnumWindows((window, data) => {
      uint owner; GetWindowThreadProcessId(window, out owner);
      if (Array.IndexOf(pids, owner) >= 0 && IsWindowVisible(window) && GetWindow(window, 4) == IntPtr.Zero) {
        var name = new System.Text.StringBuilder(128); GetClassName(window, name, 128);
        RECT r; GetWindowRect(window, out r);
        long size = (long)(r.Right - r.Left) * (r.Bottom - r.Top);
        if (name.ToString() == "Zed::Window" && size > area) { area = size; best = window; }
      }
      return true;
    }, IntPtr.Zero);
    return best;
  }

  // A shown top-level window of a system dialog of the engine's (Print): one of these processes' with exactly this
  // title, or the system's own dialog, which Windows 11 hosts outside the app (an ApplicationFrameWindow of
  // Explorer's) and titles with the app's name first, the rest in the system's language ("OpenArc", a dash, "Print").
  public static IntPtr Titled(uint[] pids, string text) {
    IntPtr found = IntPtr.Zero;
    EnumWindows((window, data) => {
      if (!IsWindowVisible(window)) return true;
      uint owner; GetWindowThreadProcessId(window, out owner);
      var title = new System.Text.StringBuilder(256); GetWindowText(window, title, 256);
      var name = new System.Text.StringBuilder(128); GetClassName(window, name, 128);
      bool ours = Array.IndexOf(pids, owner) >= 0 && title.ToString() == text;
      bool hosted = name.ToString() == "ApplicationFrameWindow" && title.ToString().StartsWith("OpenArc ");
      if (ours || hosted) { found = window; return false; }
      return true;
    }, IntPtr.Zero);
    return found;
  }

  // A dialog (class #32770) of the shell's processes: the system's file dialog.
  public static IntPtr Dialog(uint[] pids) {
    IntPtr found = IntPtr.Zero;
    EnumWindows((window, data) => {
      if (!IsWindowVisible(window)) return true;
      uint owner; GetWindowThreadProcessId(window, out owner);
      var name = new System.Text.StringBuilder(128); GetClassName(window, name, 128);
      if (Array.IndexOf(pids, owner) >= 0 && name.ToString() == "#32770") { found = window; return false; }
      return true;
    }, IntPtr.Zero);
    return found;
  }

  [DllImport("user32.dll")] static extern int GetDlgCtrlID(IntPtr hwnd);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr SendMessage(IntPtr hwnd, uint msg, IntPtr w, string l);

  // Types a path into the file dialog's name field (control 1148 in an open dialog, 1001 in a save dialog) and
  // presses its Open or Save button (IDOK).
  public static bool ChooseFile(IntPtr dialog, string path) {
    IntPtr field = IntPtr.Zero;
    EnumChildWindows(dialog, (window, data) => {
      var name = new System.Text.StringBuilder(64); GetClassName(window, name, 64);
      int id = GetDlgCtrlID(window);
      if (name.ToString() == "Edit" && (id == 1148 || id == 1001)) { field = window; return false; }
      return true;
    }, IntPtr.Zero);
    if (field == IntPtr.Zero) return false;
    SendMessage(field, 0x000C, IntPtr.Zero, path);  // WM_SETTEXT
    PostMessage(dialog, 0x0111, (IntPtr)1, IntPtr.Zero);  // WM_COMMAND IDOK
    return true;
  }

  // What the screen shows where this window is (a dialog another process may draw).
  public static void ScreenOf(IntPtr hwnd, string path) {
    RECT r; GetWindowRect(hwnd, out r);
    using (var bitmap = new Bitmap(Math.Max(1, r.Right - r.Left), Math.Max(1, r.Bottom - r.Top))) {
      using (var g = Graphics.FromImage(bitmap)) {
        g.CopyFromScreen(r.Left, r.Top, 0, 0, bitmap.Size);
      }
      bitmap.Save(path, ImageFormat.Png);
    }
  }

  [DllImport("user32.dll")] static extern bool IsWindowEnabled(IntPtr hwnd);

  [DllImport("dwmapi.dll")] static extern int DwmGetWindowAttribute(IntPtr hwnd, int attribute, out int value, int size);

  // A window's frame on the screen, whether it takes input, its owner, its styles, its region's box (0: none) and
  // whether the system keeps it off the screen (cloaked).
  public static string Info(IntPtr hwnd) {
    RECT r; GetWindowRect(hwnd, out r);
    RECT box; int region = GetWindowRgnBox(hwnd, out box);
    int cloaked; DwmGetWindowAttribute(hwnd, 14, out cloaked, 4);  // DWMWA_CLOAKED
    return r.Left + "," + r.Top + " " + (r.Right - r.Left) + "x" + (r.Bottom - r.Top) + " enabled=" + IsWindowEnabled(hwnd) +
      " owner=" + GetWindow(hwnd, 4) +  // GW_OWNER
      " style=" + GetWindowLongW(hwnd, -16).ToString("x8") + " exstyle=" + GetWindowLongW(hwnd, -20).ToString("x8") +
      " region=" + region + ":" + box.Left + "," + box.Top + "," + box.Right + "," + box.Bottom + " cloaked=" + cloaked +
      " client=" + ClientOffset(hwnd);
  }

  // Where the window's content begins in a picture of the whole window (its title bar and frame come first).
  static string ClientOffset(IntPtr hwnd) {
    RECT r; GetWindowRect(hwnd, out r);
    POINT origin = new POINT { X = 0, Y = 0 }; ClientToScreen(hwnd, ref origin);
    return (origin.X - r.Left) + "," + (origin.Y - r.Top);
  }

  // Every shown top-level window of the desktop, whichever process it is of: handle, process id, class, title.
  public static string Desktop() {
    var lines = new System.Text.StringBuilder();
    EnumWindows((window, data) => {
      if (IsWindowVisible(window)) {
        uint owner; GetWindowThreadProcessId(window, out owner);
        var name = new System.Text.StringBuilder(128); GetClassName(window, name, 128);
        var title = new System.Text.StringBuilder(256); GetWindowText(window, title, 256);
        lines.AppendFormat("{0}\t{1}\t{2}\t{3}\n", window, owner, name, title);
      }
      return true;
    }, IntPtr.Zero);
    return lines.ToString();
  }

  [DllImport("dwmapi.dll", EntryPoint = "DwmGetWindowAttribute")]
  static extern int GetBackdrop(IntPtr hwnd, int attribute, out int value, int size);
  [DllImport("dwmapi.dll", EntryPoint = "DwmSetWindowAttribute")]
  static extern int SetBackdrop(IntPtr hwnd, int attribute, ref int value, int size);

  // The window's DWMWA_SYSTEMBACKDROP_TYPE, after setting `type` when one is given.
  public static string Backdrop(IntPtr hwnd, string type) {
    int value;
    if (!string.IsNullOrEmpty(type)) {
      value = int.Parse(type);
      if (SetBackdrop(hwnd, 38, ref value, 4) != 0) return "could not set the backdrop";
    }
    return GetBackdrop(hwnd, 38, out value, 4) == 0 ? value.ToString() : "no backdrop attribute";
  }

  // Every top-level window of these processes, shown or not: handle, visible, class, title.
  public static string All(uint[] pids) {
    var lines = new System.Text.StringBuilder();
    EnumWindows((window, data) => {
      uint owner; GetWindowThreadProcessId(window, out owner);
      if (Array.IndexOf(pids, owner) >= 0) {
        var name = new System.Text.StringBuilder(128); GetClassName(window, name, 128);
        var title = new System.Text.StringBuilder(256); GetWindowText(window, title, 256);
        lines.AppendFormat("{0}\t{1}\t{2}\t{3}\n", window, IsWindowVisible(window) ? "visible" : "hidden", name, title);
      }
      return true;
    }, IntPtr.Zero);
    return lines.ToString();
  }
}
"@

# Windows of the desktop session are out of reach from an SSH session (session 0): there, an action that needs
# the shell's window runs again as a task in the signed-in user's session and its output comes back.
function Invoke-InDesktopSession {
  $result = Join-Path (Split-Path $PSCommandPath) "check-result.txt"
  Remove-Item $result -ErrorAction SilentlyContinue
  if (Test-Path -LiteralPath $result) { throw "stale desktop reply" }
  $arguments = (@($Action, $A1, $A2, $A3, $A4) | Where-Object { $_ } | ForEach-Object { '"' + $_ + '"' }) -join ' '
  # A headless console host: no console window comes up on the user's desktop or takes its focus.
  $line = 'powershell -NoProfile -ExecutionPolicy Bypass -File "' + $PSCommandPath + '" ' + $arguments + ' > "' + $result +
    '" 2>&1'
  $command = 'conhost.exe --headless cmd /c ' + $line
  if ($command.Length -gt 250) {
    # A task's command holds 261 characters at most (a link dragged in is longer): a batch file runs it instead. Its
    # first line takes the byte order mark Set-Content writes.
    $batch = Join-Path (Split-Path $PSCommandPath) "check-action.cmd"
    Set-Content -Path $batch -Encoding UTF8 -Value @("rem", "@chcp 65001 >nul", "@" + $line)
    $command = 'conhost.exe --headless cmd /c "' + $batch + '"'
  }
  $rights = if ($Action -eq "free-front") { "HIGHEST" } else { "LIMITED" }
  schtasks.exe /Create /TN $actionTask /TR $command /SC ONCE /ST 23:59 /IT /RL $rights /F /RU $env:USERNAME | Out-Null
  schtasks.exe /Run /TN $actionTask | Out-Null
  for ($i = 0; $i -lt 60; $i++) {
    Start-Sleep -Milliseconds 500
    if ((Test-Path $result) -and (Get-Content $result -ErrorAction SilentlyContinue)) { break }
  }
  schtasks.exe /Delete /TN $actionTask /F | Out-Null
  if (Test-Path $result) { Get-Content $result }
}

if ($Action -in @("shot", "windows", "tree", "focused", "click", "rclick", "drag", "move", "pointer", "text", "key", "real-input", "real-click", "real-close-titled", "real-move", "real-drag", "adopt", "front-restore", "close", "wheel", "wheel-delta", "drag-in", "ime-compose", "ime-commit", "ime-restore", "emoji", "ime-inject", "pip-shot", "all-windows", "backdrop", "forget-credentials", "screen-shot", "titled", "titled-shot", "titled-capture", "titled-close", "desktop-windows", "window-info", "capture", "file-dialog", "file-dialog-choose", "settle", "free-front") -and
    (Get-Process -Id $PID).SessionId -eq 0) {
  if ($Action -eq "close") { [void](Owned-Processes) }
  if ($Action -eq "pip-shot") { $A2 = Shell-Data }  # The scheduled task does not inherit the session's environment.
  Invoke-InDesktopSession
  exit
}

# Window rectangles and click points in device pixels, as the shell works in them.
[ShellWindow]::SetProcessDpiAwarenessContext([IntPtr](-4)) | Out-Null

# Chrome asks once per profile whether the account's password is blank, by signing in with an empty one
# (password_manager_util_win.cc), and each try is a failed sign-in in the Security log; enough of them in a few minutes
# lock the account. A fresh profile's Local State gets what Chrome writes after its check (the password unchanged
# since a minute after it was last set, and not blank), so Chrome skips it. A profile Chrome already ran keeps its own.
function Seed-PasswordCheck([string]$Data) {
  $state = Join-Path $Data "Chrome\Local State"
  if (Test-Path -LiteralPath $state) { return }
  $user = Get-LocalUser -Name $env:USERNAME -ErrorAction SilentlyContinue
  if (-not $user -or -not $user.PasswordLastSet) { return }
  # Chrome's time: microseconds since 1601, UTC.
  $changed = [int64]($user.PasswordLastSet.ToFileTimeUtc() / 10) + 60000000
  New-Item -ItemType Directory -Force -Path (Split-Path $state) | Out-Null
  $json = '{"password_manager":{"os_password_blank":false,"os_password_last_changed":"' + $changed + '"}}'
  [IO.File]::WriteAllText($state, $json)
}

function Shell-Window {
  $window = [ShellWindow]::Browser([uint32[]](@(Shell-Processes) | ForEach-Object { $_.Id }))
  if ($window -eq [IntPtr]::Zero) { throw "the shell has no window" }
  return $window
}

function Confirm-Capture([string]$Path) {
  "saved " + (Get-FileHash -Algorithm SHA256 -LiteralPath $Path -ErrorAction Stop).Hash
}

# These only look: whatever the system counts as the last input while they run is the person's.
$looks = @("shot", "settle", "windows", "tree", "focused", "all-windows", "processes", "titled", "titled-shot",
  "titled-capture", "file-dialog", "desktop-windows", "window-info", "capture", "pip-shot")

function Invoke-Action([string]$Action, [string]$A1, [string]$A2, [string]$A3, [string]$A4) {
  # A title in another script comes as base64 of its UTF-8 (windows_check.py's wire_text), decoded only
  # here, in the desktop session, so it crosses the scheduled task as base64 too.
  if ($A1 -like 'b64:*') { $A1 = [Text.Encoding]::UTF8.GetString([Convert]::FromBase64String($A1.Substring(4))) }
  # What an action sends (a posted key too) counts as the system's last input: while the person was away before
  # it, it is noted as the script's own, so the next action still finds them away.
  $away = [ShellWindow]::Idle()
  switch ($Action) {
    "idle" { Assert-Idle; "idle" }
    "start" {
      Assert-Idle
      if ($A1 -ne "$folder\openarc.exe") { throw "expected the executable beside this script" }
      # The task runs only in a signed-in desktop session; with nobody signed in (after a restart, at the sign-in
      # screen) it never starts, and the shell would seem to exit at once.
      if (-not (Get-Process explorer -ErrorAction SilentlyContinue | Where-Object { $_.SessionId -ne 0 })) {
        "error: nobody is signed in to the desktop; sign in on the machine first"
        exit 1
      }
      $data = Shell-Data
      $env:OPENARC_DATA_DIR = $data
      Seed-PasswordCheck $data
      if (-not (Test-FirewallKnows)) { Set-Content -LiteralPath $firewallPending -Value "" }
      # Started in the background, logging beside the executable; one more argument may follow.
      $log = Join-Path (Split-Path $A1) "openarc-shell.log"
      # One more argument may follow as arg:<argument>: PowerShell would take a bare --switch for a parameter.
      $extra = $A2 -replace '^arg:', ''
      if ($extra -notmatch '(^|\s)--runtime-suffix=\S+') { $extra = "--runtime-suffix=gpui-shell $extra" }
      $arguments = "--no-activate --openarc-shell-log=debug --openarc-shell-log-file=$log $extra"
      # A task that runs only in the signed-in user's session shows its windows on that desktop. It starts the shell
      # from a script beside it, which also hands it this session's OPENARC_DATA_DIR and OPENARC_SHELL_CONTROL.
      $launcher = Join-Path (Split-Path $PSCommandPath) "check-launch.ps1"
      $lines = @()
      foreach ($name in @("OPENARC_DATA_DIR", "OPENARC_SHELL_CONTROL", "OPENARC_CHAT_ROOT", "OPENARC_CHAT_TOKEN_URL",
          "OPENARC_MAX_OPENAI_URL", "OPENARC_SYSTEM_OPEN_LOG",
          "OPENARC_PARITY_AUTHENTICATION", "OPENARC_PARITY_CLIPBOARD")) {
        $value = [Environment]::GetEnvironmentVariable($name)
        if ($value) { $lines += "`$env:$name = '$value'" }
      }
      # A panic's message goes to the standard error, which the log file never sees.
      $lines += "`$env:RUST_BACKTRACE = '1'"
      # Ladybird's page windows take a check's composition (ime-inject), where no input method with one is installed.
      $lines += "`$env:OPENARC_LADYBIRD_TEST_INPUT = '1'"
      # WebView2's pages make no sound either: they play into a stand-in output stream, as Chrome's do with the
      # same switch on the shell's command line. The system's volume stays as it is.
      $lines += "`$env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = '--disable-audio-output'"
      $errors = Join-Path (Split-Path $A1) "openarc-stderr.log"
      $lines += "`$shell = Start-Process -FilePath '$A1' -ArgumentList '$arguments' -RedirectStandardError '$errors' -PassThru"
      $lines += "@(`$shell.Id, `$shell.StartTime.ToFileTimeUtc(), `$env:OPENARC_DATA_DIR) | Set-Content -Encoding UTF8 -LiteralPath '$receipt'"
      Set-Content -Path $launcher -Value $lines -Encoding UTF8
      $command = 'conhost.exe --headless powershell -NoProfile -ExecutionPolicy Bypass -File "' + $launcher + '"'
      schtasks.exe /Create /TN $shellTask /TR $command /SC ONCE /ST 23:59 /IT /RL LIMITED /F /RU $env:USERNAME | Out-Null
      schtasks.exe /Run /TN $shellTask | Out-Null
      "started"
    }
    "shot" { [ShellWindow]::Capture((Shell-Window), $A1); Confirm-Capture $A1 }
    "screen-shot" {
      $reply = [ShellWindow]::ScreenCapture((Shell-Window), $A1)
      if ($reply -eq "saved $A1") { Confirm-Capture $A1 } else { $reply }
    }
    "settle" {
      $settled = [ShellWindow]::Settle((Shell-Window), [int]$A1, [int]$A2, $A3)
      if ($A3) { Confirm-Capture $A3 } elseif ($settled) { "still" } else { "moving" }
    }
    "windows" { [ShellWindow]::List((Shell-Window)) }
    "click" { [ShellWindow]::Click((Shell-Window), [int]$A1, [int]$A2); "clicked" }
    "rclick" { [ShellWindow]::RightClick((Shell-Window), [int]$A1, [int]$A2); "right-clicked" }
    "drag" {
      $from = $A1.Split(","); $to = $A2.Split(",")
      [ShellWindow]::Drag((Shell-Window), [int]$from[0], [int]$from[1], [int]$to[0], [int]$to[1]); "dragged"
    }
    "move" { [ShellWindow]::Move((Shell-Window), [int]$A1, [int]$A2); "moved" }
    "pointer" { [ShellWindow]::Pointer((Shell-Window), [int]$A1, [int]$A2) }
    "tree" { if ($A1) { [ShellWindow]::Tree([IntPtr][long]$A1) } else { [ShellWindow]::Tree((Shell-Window)) } }
    "focused" { [ShellWindow]::FocusedWindows((Shell-Window)) }
    "text" { [ShellWindow]::Text((Shell-Window), $A1); "typed" }
    "key" { [ShellWindow]::Key((Shell-Window), [int]$A1, [string]$A2); "pressed" }
    "real-input" { [ShellWindow]::RealInput((Shell-Window), [int]$A1, [int]$A2, [int]$A3, [string]$A4, (Join-Path (Split-Path $PSCommandPath) "front-state.txt")) }
    "real-click" { [ShellWindow]::RealClick((Shell-Window), [int]$A1, [int]$A2, [string]$A3) }
    # The close button of the title bar of one of the shell's windows, by its title (Settings).
    "real-close-titled" {
      $window = [ShellWindow]::Titled([uint32[]](@(Shell-Processes) | ForEach-Object { $_.Id }), $A1)
      if ($window -ne [IntPtr]::Zero) { [ShellWindow]::RealCloseTitled((Shell-Window), $window) } else { "none" }
    }
    "adopt" { [ShellWindow]::Adopt([int]$A1) }
    "real-drag" {
      $from = $A1.Split(","); $to = $A2.Split(",")
      [ShellWindow]::RealDrag((Shell-Window), [int]$from[0], [int]$from[1], [int]$to[0], [int]$to[1])
    }
    "real-move" { [ShellWindow]::RealMove((Shell-Window), [int]$A1, [int]$A2) }
    "free-front" { [ShellWindow]::FreeFront() }
    "front-restore" { [ShellWindow]::FrontRestore((Shell-Window), (Join-Path (Split-Path $PSCommandPath) "front-state.txt")) }
    "wheel" { [ShellWindow]::Wheel((Shell-Window), [int]$A1, [int]$A2, [int]$A3); "scrolled" }
    # The delta comes as =<delta>: a bare negative number would read as a parameter's name.
    "wheel-delta" { [ShellWindow]::WheelDelta((Shell-Window), [int]$A1, [int]$A2, [int]$A3.TrimStart("="), $A4 -eq "sideways"); "scrolled" }
    "drag-in" { [ShellWindow]::DragIn((Shell-Window), [int]$A1, [int]$A2, $A3, $A4) }
    "ime-compose" { [ShellWindow]::ImeCompose((Shell-Window), [int]$A1, [int]$A2, $A3, (Join-Path (Split-Path $PSCommandPath) "ime-state.txt")) }
    "ime-commit" { [ShellWindow]::ImeCommit((Shell-Window), [int]$A1, (Join-Path (Split-Path $PSCommandPath) "ime-state.txt")) }
    "ime-inject" { [ShellWindow]::ImeInject((Shell-Window), [int]$A1, [int]$A2, $A3, $A4) }
    "emoji" {
      $reply = [ShellWindow]::Emoji((Shell-Window), [int]$A1, [int]$A2, $A3)
      if ($reply -eq "inserted") { Confirm-Capture $A3 } else { $reply }
    }
    "ime-restore" { [ShellWindow]::ImeRestore((Shell-Window), (Join-Path (Split-Path $PSCommandPath) "ime-state.txt")) }
    "close" { [ShellWindow]::Close((Shell-Window)); "closing" }
    # A system dialog of the shell's processes by its title (the print dialog): whether it shows, its picture, closing it.
    "titled" {
      $window = [ShellWindow]::Titled([uint32[]](@(Shell-Processes) | ForEach-Object { $_.Id }), $A1)
      if ($window -ne [IntPtr]::Zero) { "shown $window" } else { "none" }
    }
    "titled-shot" {
      $window = [ShellWindow]::Titled([uint32[]](@(Shell-Processes) | ForEach-Object { $_.Id }), $A1)
      if ($window -ne [IntPtr]::Zero) { [ShellWindow]::ScreenOf($window, $A2); Confirm-Capture $A2 } else { "none" }
    }
    "titled-capture" {
      $window = [ShellWindow]::Titled([uint32[]](@(Shell-Processes) | ForEach-Object { $_.Id }), $A1)
      if ($window -ne [IntPtr]::Zero) { [ShellWindow]::Capture($window, $A2); Confirm-Capture $A2 } else { "none" }
    }
    "titled-close" {
      $window = [ShellWindow]::Titled([uint32[]](@(Shell-Processes) | ForEach-Object { $_.Id }), $A1)
      if ($window -ne [IntPtr]::Zero) { [ShellWindow]::Close($window); "closing" } else { "none" }
    }
    # The system's file dialog of the shell's processes: whether it shows, and choosing a file in it.
    "file-dialog" {
      $window = [ShellWindow]::Dialog([uint32[]](@(Shell-Processes) | ForEach-Object { $_.Id }))
      if ($window -ne [IntPtr]::Zero) { "shown $window" } else { "none" }
    }
    "file-dialog-choose" {
      $window = [ShellWindow]::Dialog([uint32[]](@(Shell-Processes) | ForEach-Object { $_.Id }))
      if ($window -ne [IntPtr]::Zero -and [ShellWindow]::ChooseFile($window, $A1)) { "chosen" } else { "none" }
    }
    "forget-credentials" { [ShellWindow]::Forget($A1) }
    "desktop-windows" { [ShellWindow]::Desktop() }
    # The toasts an app id has in the notification center, one per line: their texts, separated by " | ".
    "toasts" {
      [Console]::OutputEncoding = [Text.Encoding]::UTF8
      $null = [Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime]
      foreach ($toast in [Windows.UI.Notifications.ToastNotificationManager]::History.GetHistory($A1)) {
        ($toast.Content.GetElementsByTagName("text") | ForEach-Object { $_.InnerText }) -join " | "
      }
    }
    # One of the shell's windows by its handle (`all-windows` lists them), as PrintWindow draws it.
    "capture" {
      $ids = [uint32[]](@(Shell-Processes) | ForEach-Object { $_.Id })
      if ([ShellWindow]::All($ids) -notmatch "(?m)^$([long]$A1)\t") { throw "not a window of the shell" }
      [ShellWindow]::Capture([IntPtr][long]$A1, $A2); Confirm-Capture $A2
    }
    "window-info" { if ($A1) { [ShellWindow]::Info([IntPtr][long]$A1) } else { [ShellWindow]::Info((Shell-Window)) } }
    "pip-shot" {
      if ($A2) { $env:OPENARC_DATA_DIR = $A2 }
      [ShellWindow]::PipShot([uint32[]](@(Owned-Processes) | ForEach-Object { $_.Id }), $A1)
    }
    "backdrop" { [ShellWindow]::Backdrop((Shell-Window), $A1) }
    "all-windows" { [ShellWindow]::All([uint32[]](@(Shell-Processes) | ForEach-Object { $_.Id })) }
    "processes" {
      $ids = @(Shell-Processes | ForEach-Object { $_.Id })
      Get-CimInstance Win32_Process | Where-Object { $ids -contains $_.ProcessId } |
        ForEach-Object { "{0}`t{1}`t{2}" -f $_.ProcessId, $_.Name, $_.CommandLine }
    }
    "helper" {
      cmd.exe /c "schtasks /End /TN $helperTask >nul 2>&1"
      Remove-Item -LiteralPath $helperPort -ErrorAction SilentlyContinue
      # Its actions need no apartment of their own (-MTA): a thread that owns windows and waits for the next one would
      # hold up every app that sends a message to all windows.
      $command = 'conhost.exe --headless powershell -NoProfile -MTA -ExecutionPolicy Bypass -File "' + $PSCommandPath +
        '" serve ' + $A1 + ' "' + (Shell-Data) + '"'
      if ($command.Length -gt 250) { throw "the helper's command is too long for a task" }
      schtasks.exe /Create /TN $helperTask /TR $command /SC ONCE /ST 23:59 /IT /RL LIMITED /F /RU $env:USERNAME | Out-Null
      schtasks.exe /Run /TN $helperTask | Out-Null
      for ($i = 0; $i -lt 200; $i++) {
        $port = "$(Get-Content -LiteralPath $helperPort -ErrorAction SilentlyContinue)"
        if ($port -match '^[0-9]+$') { break }
        Start-Sleep -Milliseconds 100
      }
      "port $port"
    }
    # Chrome's Cast dialog listens on the network, and the firewall asks about each program once: over a dimmed screen,
    # in front of everything, until somebody answers. The check needs no such permission. Only the question that came
    # up for this folder's engine since its copy started is closed, which leaves the engine blocked.
    "refuse-firewall" {
      if (-not (Test-Path -LiteralPath $firewallPending) -or -not (Test-FirewallKnows)) { "none"; return }
      $since = (Get-Item -LiteralPath $firewallPending).LastWriteTime
      $questions = @(Get-CimInstance Win32_Process -Filter "Name='PickerHost.exe'" | Where-Object {
        $_.CommandLine -match 'FirewallNotificationDialogServer' -and $_.CreationDate -gt $since })
      $questions | ForEach-Object { Stop-Process -Id $_.ProcessId -Force }
      Remove-Item -LiteralPath $firewallPending
      "refused=$($questions.Count)"
    }
    "stop" {
      if ($A1 -eq "helper") {
        cmd.exe /c "schtasks /End /TN $helperTask >nul 2>&1 & schtasks /Delete /TN $helperTask /F >nul 2>&1"
        Remove-Item -LiteralPath $helperPort -ErrorAction SilentlyContinue
      }
      $remaining = @(Owned-Processes)
      $remaining | Stop-Process -Force
      if ((Test-Path -LiteralPath $receipt) -and @(Get-Content -LiteralPath $receipt)[2] -eq (Shell-Data)) {
        schtasks.exe /Delete /TN $shellTask /F 2>$null | Out-Null
        Remove-Item -LiteralPath $receipt
      }
      if ($remaining.Count) { "forced=$($remaining.Count)" } else { "stopped" }
    }
    default { throw "unknown action $Action" }
  }
  if ($away -ge 120 -and $Action -ne "adopt" -and $Action -notin $looks) { [ShellWindow]::Sent($away) }
}

function Get-Answer([string]$Line) {
  try {
    $request = $Line | ConvertFrom-Json
    $arguments = @($request.arguments)
    if ($request.action -eq "close") { [void](Owned-Processes) }
    $output = Invoke-Action $request.action $arguments[0] $arguments[1] $arguments[2] $arguments[3]
    $answer = @{ output = (@($output) | ForEach-Object { "$_" }) -join "`n"; failed = $false }
  } catch {
    $answer = @{ output = "$($_.Exception.Message)"; failed = $true }
  }
  return ConvertTo-Json $answer -Compress
}

function Start-Serving([string]$Token) {
  # Only this machine can connect, and only what knows the token is answered.
  $listener = New-Object Net.Sockets.TcpListener([Net.IPAddress]::Loopback, 0)
  $listener.Start()
  $client = $null
  try {
    Set-Content -LiteralPath $helperPort -Value $listener.LocalEndpoint.Port
    $utf8 = New-Object Text.UTF8Encoding($false)
    $deadline = [DateTime]::UtcNow.AddSeconds(60)
    while ($true) {
      while (-not $listener.Pending()) {
        if ([DateTime]::UtcNow -gt $deadline) { return }
        Start-Sleep -Milliseconds 50
      }
      $client = $listener.AcceptTcpClient()
      $client.NoDelay = $true
      $client.ReceiveTimeout = 5000
      $reader = New-Object IO.StreamReader($client.GetStream(), $utf8)
      try { $known = $reader.ReadLine() -ceq $Token } catch { $known = $false }
      if ($known) { break }
      $client.Close()
    }
    $listener.Stop()
    $client.ReceiveTimeout = 0
    $writer = New-Object IO.StreamWriter($client.GetStream(), $utf8)
    $writer.AutoFlush = $true
    $writer.WriteLine((ConvertTo-Json @{ output = "ready"; failed = $false } -Compress))
    while ($null -ne ($line = $reader.ReadLine())) { $writer.WriteLine((Get-Answer $line)) }
  } finally {
    $listener.Stop()
    if ($client) { $client.Close() }
  }
}

if ($Action -eq "serve") {
  $env:OPENARC_DATA_DIR = $A2
  Start-Serving $A1
} else {
  Invoke-Action $Action $A1 $A2 $A3 $A4
}
