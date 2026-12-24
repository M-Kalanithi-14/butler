# Plain Win32 helpers for the installer tests (no WinForms, no UI Automation), so that they compile the same in
# Windows PowerShell 5.1 and in PowerShell 7. Dot-source this file.
#  [EnvListener]  a hidden top-level window that counts WM_SETTINGCHANGE "Environment" broadcasts
#                 (message-only windows do not get broadcasts, so this is a normal top-level window that is never shown)
#  [Win]          find the dialog of a process, its buttons by text, click them (BM_CLICK), dump all windows
Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;
using System.Text.RegularExpressions;
using System.Threading;

public static class EnvListener {
  public static int Count;
  delegate IntPtr WndProcDelegate(IntPtr h, uint m, IntPtr w, IntPtr l);
  [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
  struct WNDCLASS { public uint style; public IntPtr lpfnWndProc; public int cbClsExtra, cbWndExtra; public IntPtr hInstance, hIcon, hCursor, hbrBackground; public string lpszMenuName, lpszClassName; }
  [StructLayout(LayoutKind.Sequential)]
  struct MSG { public IntPtr hwnd; public uint message; public IntPtr wParam, lParam; public uint time; public int x, y; }
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern ushort RegisterClassW(ref WNDCLASS c);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr CreateWindowExW(uint ex, string cls, string name, uint style, int x, int y, int w, int h, IntPtr parent, IntPtr menu, IntPtr inst, IntPtr p);
  [DllImport("user32.dll")] static extern IntPtr DefWindowProcW(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] static extern int GetMessageW(out MSG m, IntPtr h, uint a, uint b);
  [DllImport("user32.dll")] static extern bool TranslateMessage(ref MSG m);
  [DllImport("user32.dll")] static extern IntPtr DispatchMessageW(ref MSG m);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr FindWindowW(string cls, string name);
  [DllImport("user32.dll")] static extern IntPtr SendMessageW(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("kernel32.dll")] static extern IntPtr GetModuleHandleW(string n);
  static WndProcDelegate keep;
  static IntPtr Proc(IntPtr h, uint m, IntPtr w, IntPtr l) {
    if (m == 0x1A && l != IntPtr.Zero && Marshal.PtrToStringUni(l) == "Environment") Interlocked.Increment(ref Count);
    return DefWindowProcW(h, m, w, l);
  }
  public static void Start() {
    var ready = new ManualResetEvent(false);
    var t = new Thread(() => {
      keep = Proc;
      var c = new WNDCLASS();
      c.lpfnWndProc = Marshal.GetFunctionPointerForDelegate(keep);
      c.hInstance = GetModuleHandleW(null);
      c.lpszClassName = "ButlerEnvListener";
      RegisterClassW(ref c);
      CreateWindowExW(0, "ButlerEnvListener", "Butler test listener", 0x80000000u, 0, 0, 0, 0, IntPtr.Zero, IntPtr.Zero, c.hInstance, IntPtr.Zero);
      ready.Set();
      MSG m;
      while (GetMessageW(out m, IntPtr.Zero, 0, 0) > 0) { TranslateMessage(ref m); DispatchMessageW(ref m); }
    });
    t.IsBackground = true;
    t.Start();
    ready.WaitOne();
  }
  /// Sends one "Environment" message straight to the listener (self test; nothing else gets it).
  public static void SelfTest() {
    IntPtr h = FindWindowW("ButlerEnvListener", null);
    IntPtr s = Marshal.StringToHGlobalUni("Environment");
    SendMessageW(h, 0x1A, IntPtr.Zero, s);
    Marshal.FreeHGlobal(s);
  }
}

public static class Win {
  public delegate bool EnumProc(IntPtr h, IntPtr l);
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
  [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc p, IntPtr l);
  [DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr parent, EnumProc p, IntPtr l);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassNameW(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowTextW(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] static extern bool IsWindowEnabled(IntPtr h);
  [DllImport("user32.dll")] static extern IntPtr SendMessageW(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] static extern bool PostMessageW(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] static extern int GetDlgCtrlID(IntPtr h);
  [DllImport("user32.dll")] static extern IntPtr GetParent(IntPtr h);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr dc, uint flags);

  public static string Text(IntPtr h) { var s = new StringBuilder(512); GetWindowTextW(h, s, s.Capacity); return s.ToString(); }
  public static string Class(IntPtr h) { var s = new StringBuilder(256); GetClassNameW(h, s, s.Capacity); return s.ToString(); }
  public static uint Pid(IntPtr h) { uint p; GetWindowThreadProcessId(h, out p); return p; }

  public static List<IntPtr> Tops() {
    var l = new List<IntPtr>();
    EnumWindows((h, _) => { if (IsWindowVisible(h)) l.Add(h); return true; }, IntPtr.Zero);
    return l;
  }
  public static List<IntPtr> Children(IntPtr top) {
    var l = new List<IntPtr>();
    EnumChildWindows(top, (h, _) => { l.Add(h); return true; }, IntPtr.Zero);
    return l;
  }
  /// The first visible top-level window of the process (an NSIS dialog has the class #32770), or zero.
  public static IntPtr TopOf(uint pid) {
    foreach (var h in Tops()) if (Pid(h) == pid && Class(h) == "#32770") return h;
    foreach (var h in Tops()) if (Pid(h) == pid && Text(h).Length > 0) return h;
    return IntPtr.Zero;
  }
  /// The visible top-level window of the process (a dialog, a message box) that has such a button, or zero.
  public static IntPtr WindowWith(uint pid, string pattern) {
    foreach (var h in Tops()) if (Pid(h) == pid && FindButton(h, pattern) != IntPtr.Zero) return h;
    return IntPtr.Zero;
  }
  /// A visible, enabled button or radio button whose text (without the & marks) matches the regular expression, or zero.
  public static IntPtr FindButton(IntPtr top, string pattern) {
    var re = new Regex(pattern);
    foreach (var c in Children(top)) {
      if (Class(c) != "Button" || !IsWindowVisible(c) || !IsWindowEnabled(c)) continue;
      if (re.IsMatch(Text(c).Replace("&", ""))) return c;
    }
    return IntPtr.Zero;
  }
  // Posted, not sent: a page change runs inside the click handler (nsDialogs::Show loops there), so a sent message would
  // not return until the next page is closed. It is the message a real click makes: WM_COMMAND, BN_CLICKED, to the parent.
  public static void Click(IntPtr button) {
    PostMessageW(GetParent(button), 0x0111, (IntPtr)(GetDlgCtrlID(button) & 0xFFFF), button);
  }

  /// Selects a radio button: a click that changes no page, so it can be sent (BM_CLICK) and waited for.
  public static void Choose(IntPtr radio) { SendMessageW(radio, 0x00F5, IntPtr.Zero, IntPtr.Zero); }

  /// Every visible top-level window: process id, class, title, and the texts of its buttons.
  public static string Dump() {
    var sb = new StringBuilder();
    foreach (var h in Tops()) {
      var btn = new List<string>();
      foreach (var c in Children(h)) if (Class(c) == "Button") btn.Add((IsWindowEnabled(c) ? "" : "(off)") + Text(c));
      sb.AppendLine(string.Format("pid {0,6}  class {1,-24} title '{2}'  buttons [{3}]", Pid(h), Class(h), Text(h), string.Join(" | ", btn)));
    }
    return sb.ToString();
  }
}
'@
