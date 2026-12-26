# The desktop as a person has it: real key presses and clicks, pictures of the screen. Dot-sourced by
# smoke.ps1.

Add-Type -AssemblyName System.Drawing
Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;

public static class Desk {
    [StructLayout(LayoutKind.Sequential)] public struct POINT { public int X, Y; }
    [StructLayout(LayoutKind.Sequential)] public struct RECT { public int Left, Top, Right, Bottom; }
    [StructLayout(LayoutKind.Sequential)] struct KEYBDINPUT { public ushort Vk, Scan; public uint Flags, Time; public IntPtr Extra; }
    // (the union is as big as its mouse member: 32 bytes)
    [StructLayout(LayoutKind.Explicit, Size = 40)] struct INPUT { [FieldOffset(0)] public uint Type; [FieldOffset(8)] public KEYBDINPUT Key; }

    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    struct DEVMODE {
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 32)] public string DeviceName;
        public ushort SpecVersion, DriverVersion, Size, DriverExtra;
        public uint Fields;
        public int PositionX, PositionY;
        public uint Orientation, FixedOutput;
        public short Color, Duplex, YResolution, TTOption, Collate;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 32)] public string FormName;
        public ushort LogPixels;
        public uint BitsPerPel, Width, Height, Flags, Frequency, a, b, c, d, e, f, g, h;
    }

    [DllImport("user32.dll", SetLastError = true)] static extern uint SendInput(uint n, INPUT[] inputs, int size);
    [DllImport("user32.dll")] static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] static extern void mouse_event(uint flags, uint x, uint y, uint data, IntPtr extra);
    [DllImport("user32.dll")] static extern uint MapVirtualKeyW(uint code, uint type);
    [DllImport("user32.dll")] static extern bool SetForegroundWindow(IntPtr w);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr w);
    [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr w);
    [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr w, int how);
    [DllImport("user32.dll")] public static extern uint GetDoubleClickTime();
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr w, out RECT r);
    [DllImport("user32.dll", SetLastError = true)] static extern bool SetWindowPos(IntPtr w, IntPtr after, int x, int y, int width, int height, uint flags);
    [DllImport("user32.dll")] static extern bool GetClientRect(IntPtr w, out RECT r);
    [DllImport("user32.dll")] static extern bool ClientToScreen(IntPtr w, ref POINT p);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr w, out uint pid);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowTextW(IntPtr w, StringBuilder s, int n);
    [DllImport("user32.dll")] static extern int GetSystemMetrics(int i);
    [DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr c);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern bool EnumDisplaySettingsW(string d, int m, ref DEVMODE v);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int ChangeDisplaySettingsW(ref DEVMODE v, uint flags);

    [DllImport("user32.dll")] static extern IntPtr SendMessageTimeoutW(IntPtr w, uint m, IntPtr wp, IntPtr lp, uint how, uint ms, out IntPtr answer);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern bool ShutdownBlockReasonQuery(IntPtr w, StringBuilder s, ref uint n);

    // What Windows sends as it shuts down, to every top-level window of the process, hidden ones too:
    // tao ends the program from a hidden one. The lowest answer: 0 when one refuses, -1 when one has
    // not answered in 10 s, or ended.
    public static long EndSession(uint process, uint message, int ends) {
        var all = new List<IntPtr>();
        EnumWindows((w, l) => { uint pid; GetWindowThreadProcessId(w, out pid); if (pid == process) all.Add(w); return true; }, IntPtr.Zero);
        long lowest = long.MaxValue;
        foreach (var w in all) {
            IntPtr answer;
            var sent = SendMessageTimeoutW(w, message, new IntPtr(ends), IntPtr.Zero, 0, 10000, out answer) != IntPtr.Zero;
            lowest = Math.Min(lowest, sent ? answer.ToInt64() : -1);
        }
        return lowest;
    }

    // What the window gives Windows for not shutting down, or null.
    public static string BlockReason(IntPtr w) {
        uint n = 400;
        var s = new StringBuilder((int)n);
        return ShutdownBlockReasonQuery(w, s, ref n) ? s.ToString() : null;
    }

    delegate bool OnWindow(IntPtr w, IntPtr l);
    [DllImport("user32.dll")] static extern bool EnumWindows(OnWindow f, IntPtr l);

    const uint UP = 2, EXTENDED = 1, UNICODE = 4;

    static INPUT Input(ushort vk, ushort scan, uint flags) {
        return new INPUT { Type = 1, Key = new KEYBDINPUT { Vk = vk, Scan = scan, Flags = flags } };
    }

    static void Send(INPUT[] inputs) {
        if (SendInput((uint)inputs.Length, inputs, 40) != inputs.Length)
            throw new Exception("SendInput was refused: " + Marshal.GetLastWin32Error());
    }

    // Presses the keys in order and lets them go in the reverse order.
    public static void Chord(int[] keys) {
        var inputs = new INPUT[keys.Length * 2];
        for (int i = 0; i < keys.Length; i++) {
            ushort vk = (ushort)keys[i], scan = (ushort)MapVirtualKeyW(vk, 0);
            // Page Up to Down (0x21 to 0x28), Insert, Delete
            uint flags = (vk >= 0x21 && vk <= 0x28) || vk == 0x2D || vk == 0x2E ? EXTENDED : 0;
            inputs[i] = Input(vk, scan, flags);
            inputs[inputs.Length - 1 - i] = Input(vk, scan, flags | UP);
        }
        Send(inputs);
    }

    public static void Type(string text) {
        foreach (char c in text) Send(new[] { Input(0, c, UNICODE), Input(0, c, UNICODE | UP) });
    }

    // A left click at a point of the screen; the pointer then leaves for the corner, where it
    // hovers nothing.
    public static void Click(int x, int y) {
        Point(x, y);
        Press();
        System.Threading.Thread.Sleep(100);
        SetCursorPos(0, 0);
    }

    public static void Point(int x, int y) {
        SetCursorPos(x, y);
        System.Threading.Thread.Sleep(100);
    }

    // A press and its release, where the pointer is.
    public static void Press() {
        mouse_event(2, 0, 0, 0, IntPtr.Zero);
        mouse_event(4, 0, 0, 0, IntPtr.Zero);
    }

    [DllImport("user32.dll")] static extern IntPtr WindowFromPoint(POINT p);
    [DllImport("user32.dll")] static extern IntPtr GetAncestor(IntPtr w, uint how);

    // The top-level window under a point of the screen: what a real click there would reach.
    public static IntPtr TopAt(int x, int y) { return GetAncestor(WindowFromPoint(new POINT { X = x, Y = y }), 2); }

    // A side button of the mouse (1: XButton1, back; 2: XButton2, forward) pressed and let go at
    // a point; the pointer then leaves for the corner.
    public static void SideButton(int x, int y, uint which) {
        Point(x, y);
        mouse_event(0x80, 0, 0, which, IntPtr.Zero);
        System.Threading.Thread.Sleep(50);
        mouse_event(0x100, 0, 0, which, IntPtr.Zero);
        System.Threading.Thread.Sleep(100);
        SetCursorPos(0, 0);
    }

    // A left drag from one point to another, in steps the page hears as moves; the pointer then
    // leaves for the corner.
    public static void Drag(int x1, int y1, int x2, int y2, int steps) {
        Point(x1, y1);
        mouse_event(2, 0, 0, 0, IntPtr.Zero);
        System.Threading.Thread.Sleep(60);
        for (int i = 1; i <= steps; i++) {
            SetCursorPos(x1 + (x2 - x1) * i / steps, y1 + (y2 - y1) * i / steps);
            System.Threading.Thread.Sleep(40);
        }
        System.Threading.Thread.Sleep(100);
        mouse_event(4, 0, 0, 0, IntPtr.Zero);
        System.Threading.Thread.Sleep(100);
        SetCursorPos(0, 0);
    }

    // Windows gives the foreground to who had the last input: a lone Alt release is one.
    public static void Raise(IntPtr w) {
        Send(new[] { Input(0x12, 0, UP) });
        SetForegroundWindow(w);
    }

    public static string Title(IntPtr w) {
        var s = new StringBuilder(256);
        GetWindowTextW(w, s, s.Capacity);
        return s.ToString();
    }

    // The top-level windows of a process: handle, visible or not, size, title.
    public static object[][] Windows(uint process) {
        var found = new List<object[]>();
        EnumWindows((w, l) => {
            uint pid; GetWindowThreadProcessId(w, out pid);
            RECT r; GetWindowRect(w, out r);
            if (pid == process) found.Add(new object[] { w, IsWindowVisible(w), r.Right - r.Left, r.Bottom - r.Top, Title(w) });
            return true;
        }, IntPtr.Zero);
        return found.ToArray();
    }

    public static POINT Client(IntPtr w) { var p = new POINT(); ClientToScreen(w, ref p); return p; }

    // The window without the border Windows keeps around it (wider than one sees, it may go off
    // the screen), on the screen.
    public static RECT Inside(IntPtr w) {
        RECT r; GetClientRect(w, out r);
        var p = Client(w);
        return new RECT { Left = p.X, Top = p.Y, Right = p.X + r.Right, Bottom = p.Y + r.Bottom };
    }

    // Gives the window this place, its frame included.
    public static void Place(IntPtr w, int x, int y, int width, int height) {
        if (!SetWindowPos(w, IntPtr.Zero, x, y, width, height, 0x14))
            throw new Exception("SetWindowPos was refused: " + Marshal.GetLastWin32Error());
    }

    public static int[] Screen() { return new[] { GetSystemMetrics(0), GetSystemMetrics(1) }; }

    static DEVMODE Mode(int n, out bool there) {
        var mode = new DEVMODE { Size = (ushort)Marshal.SizeOf<DEVMODE>() };
        there = EnumDisplaySettingsW(null, n, ref mode);
        return mode;
    }

    // The sizes the screen can take.
    public static string[] Sizes() {
        var sizes = new List<string>();
        for (int n = 0; ; n++) {
            bool there; var mode = Mode(n, out there);
            if (!there) return sizes.ToArray();
            string size = mode.Width + "x" + mode.Height;
            if (!sizes.Contains(size)) sizes.Add(size);
        }
    }

    public static int Resize(uint width, uint height) {
        bool there; var mode = Mode(-1, out there);
        mode.Width = width; mode.Height = height; mode.Fields = 0x180000;
        return ChangeDisplaySettingsW(ref mode, 0);
    }
}
'@

$KeyCodes = @{
    Ctrl = 0x11; Shift = 0x10; Alt = 0x12; Enter = 0x0D; Escape = 0x1B; Tab = 0x09; Back = 0x08; Space = 0x20
    PageUp = 0x21; PageDown = 0x22; End = 0x23; Home = 0x24; Left = 0x25; Up = 0x26; Right = 0x27; Down = 0x28; Insert = 0x2D
    A = 0x41; F = 0x46; J = 0x4A; Q = 0x51; S = 0x53; U = 0x55; W = 0x57; Z = 0x5A
    F2 = 0x71; F3 = 0x72; F4 = 0x73; F5 = 0x74; F6 = 0x75; F7 = 0x76; F8 = 0x77; F9 = 0x78; F11 = 0x7A
    # (the key of `/` on the runner's US keyboard)
    Slash = 0xBF
}

# Presses `Ctrl+Q` and the like in Hold's window, which must be in front: keys never go elsewhere.
function Send-Keys([string]$Chord) {
    Assert-Front
    [Desk]::Chord([int[]]@($Chord -split '\+' | ForEach-Object {
                if (-not $KeyCodes.ContainsKey($_)) { throw "unknown key $_" }
                $KeyCodes[$_]
            }))
    Start-Sleep -Milliseconds 60
}

function Send-Text([string]$Text) {
    Assert-Front
    [Desk]::Type($Text)
    Start-Sleep -Milliseconds 100
}

function Assert-Front {
    for ($i = 0; $i -lt 10; $i++) {
        $front = [Desk]::GetForegroundWindow()
        if ($front -eq $script:Window) { return }
        [Desk]::Raise($script:Window)
        Start-Sleep -Milliseconds 200
    }
    throw "Hold's window does not come to the front; « $([Desk]::Title($front)) » is there"
}

$script:ShotNumber = 0
$script:LastShot = $null

# A picture of the whole screen: another program's window or a dialog shows too.
function Save-Shot([string]$Name) {
    Start-Sleep -Milliseconds 400
    $size = [Desk]::Screen()
    $bitmap = [System.Drawing.Bitmap]::new($size[0], $size[1])
    $canvas = [System.Drawing.Graphics]::FromImage($bitmap)
    $canvas.CopyFromScreen(0, 0, 0, 0, $bitmap.Size)
    $canvas.Dispose()
    $script:ShotNumber++
    $file = '{0:D2}-{1}.png' -f $script:ShotNumber, $Name
    $bitmap.Save((Join-Path $Out $file), [System.Drawing.Imaging.ImageFormat]::Png)
    if ($script:LastShot) { $script:LastShot.Dispose() }
    $script:LastShot = $bitmap
    $script:Shots.Add($file)
}

# How many colours a grid over Hold's window finds in the last picture: a blank one has a few.
function Get-ColourCount {
    $r = [Desk+RECT]::new()
    [void][Desk]::GetWindowRect($script:Window, [ref]$r)
    $seen = [System.Collections.Generic.HashSet[int]]::new()
    for ($y = [math]::Max(0, $r.Top); $y -lt [math]::Min($r.Bottom, $script:LastShot.Height); $y += 3) {
        for ($x = [math]::Max(0, $r.Left); $x -lt [math]::Min($r.Right, $script:LastShot.Width); $x += 3) {
            [void]$seen.Add($script:LastShot.GetPixel($x, $y).ToArgb())
        }
    }
    $seen.Count
}
