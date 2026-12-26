# Drag and drop (lot 8, PR 15): inside Hold, with Échap and the right button's menu, out to Explorer and the Desktop,
# in from Explorer, a text from another program (decisions 211 to 213), and to a new mail of Outlook when Outlook is
# installed. Real presses, on folders of their own under $Work; the Desktop's file is made by the drop and taken away
# after it. Runner only: never on someone's own machine.
# Dot-sourced by smoke.ps1, after mouse.ps1 (Get-ScreenPoint, Assert-HoldAt).

Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
using System.Text;

public static class Drop {
    [DllImport("user32.dll")] static extern void mouse_event(uint flags, uint x, uint y, uint data, IntPtr extra);
    [DllImport("user32.dll")] static extern int GetSystemMetrics(int index);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassNameW(IntPtr w, StringBuilder s, int n);

    // The system's drag loop follows real moves: absolute ones, in the 0 to 65535 of the main screen.
    static void To(int x, int y) {
        uint ax = (uint)(x * 65535 / (GetSystemMetrics(0) - 1)), ay = (uint)(y * 65535 / (GetSystemMetrics(1) - 1));
        mouse_event(0x8001, ax, ay, 0, IntPtr.Zero);
    }

    // The button pressed at a point, the pointer then going to another in steps, the button still held.
    public static void Hold(int x1, int y1, int x2, int y2, int steps, bool right) {
        To(x1, y1);
        System.Threading.Thread.Sleep(100);
        mouse_event(right ? 8u : 2u, 0, 0, 0, IntPtr.Zero);
        System.Threading.Thread.Sleep(80);
        for (int i = 1; i <= steps; i++) {
            To(x1 + (x2 - x1) * i / steps, y1 + (y2 - y1) * i / steps);
            System.Threading.Thread.Sleep(50);
        }
        // (the drop events come as the pointer moves: one more, in place)
        To(x2 + 1, y2);
        System.Threading.Thread.Sleep(150);
        To(x2, y2);
        System.Threading.Thread.Sleep(150);
    }

    public static void Let(bool right) {
        mouse_event(right ? 0x10u : 4u, 0, 0, 0, IntPtr.Zero);
        System.Threading.Thread.Sleep(200);
    }

    public static string Class(IntPtr w) {
        var s = new StringBuilder(256);
        GetClassNameW(w, s, s.Capacity);
        return s.ToString();
    }
}
'@

# A text dragged as a browser drags one (decisions 184, 211 to 213): a small window of the smoke's own, the button pressed
# on it, an OLE drag of a text alone (no file) started from it, the pointer taken in steps to a point, held there until End
# lets the button go. Real presses too: runner only.
# (pwsh 7 references only what is named: threads and WinForms' parts too)
$TextDragRefs = if ($PSVersionTable.PSEdition -eq 'Core') {
    'System.Windows.Forms', 'System.Windows.Forms.Primitives', 'System.Drawing', 'System.Drawing.Primitives', 'System.Threading',
    'System.Threading.Thread', 'System.Runtime', 'System.ComponentModel.Primitives', 'System.Runtime.InteropServices'
}
else { 'System.Windows.Forms', 'System.Drawing' }
Add-Type -AssemblyName System.Windows.Forms
Add-Type -ReferencedAssemblies $TextDragRefs -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
using System.Threading;
using System.Windows.Forms;

public static class TextDrag {
    [DllImport("user32.dll")] static extern void mouse_event(uint flags, uint x, uint y, uint data, IntPtr extra);
    [DllImport("user32.dll")] static extern int GetSystemMetrics(int index);

    static Thread drag;
    static Form form;
    static ManualResetEvent let;
    static string effect;
    public static bool Began;
    public static int Feedbacks;
    public static string LastEffect;
    public static string FirstButton;

    static string ButtonIn(QueryContinueDragEventArgs e) { return (e.KeyState & 1) != 0 ? "pressed" : "let go"; }

    // The start the step had before (the drag begun straight after mouse_event, the form's thread not yet holding the
    // press), kept as a probe of the cause: it cancels at the loop's first question, so nothing is dropped anywhere, and
    // says how the loop read the button there.
    public static string Probe(int x, int y) {
        string seen = null;
        var t = new Thread(() => {
            var f = new Form { FormBorderStyle = FormBorderStyle.None, ShowInTaskbar = false, TopMost = true,
                StartPosition = FormStartPosition.Manual, Left = x - 40, Top = y - 20, Width = 80, Height = 40 };
            f.QueryContinueDrag += (s, e) => { if (seen == null) seen = ButtonIn(e); e.Action = DragAction.Cancel; };
            f.Show();
            Application.DoEvents();
            To(x, y);
            Thread.Sleep(150);
            mouse_event(2, 0, 0, 0, IntPtr.Zero);
            Thread.Sleep(80);
            f.DoDragDrop(new DataObject(DataFormats.UnicodeText, "sonde"), DragDropEffects.Copy);
            mouse_event(4, 0, 0, 0, IntPtr.Zero);
            Thread.Sleep(150);
            Application.DoEvents();
            f.Close();
        });
        t.IsBackground = true;
        t.SetApartmentState(ApartmentState.STA);
        t.Start();
        t.Join(10000);
        return seen ?? "never asked";
    }

    static void To(int x, int y) {
        uint ax = (uint)(x * 65535 / (GetSystemMetrics(0) - 1)), ay = (uint)(y * 65535 / (GetSystemMetrics(1) - 1));
        mouse_event(0x8001, ax, ay, 0, IntPtr.Zero);
    }

    public static void Begin(string text, int x1, int y1, int x2, int y2, int steps) {
        let = new ManualResetEvent(false);
        effect = null; Began = false; Feedbacks = 0; LastEffect = null; FirstButton = null;
        drag = new Thread(() => {
            form = new Form { FormBorderStyle = FormBorderStyle.None, ShowInTaskbar = false, TopMost = true,
                StartPosition = FormStartPosition.Manual, Left = x1 - 40, Top = y1 - 20, Width = 80, Height = 40 };
            form.GiveFeedback += (s, e) => { Feedbacks++; LastEffect = e.Effect.ToString(); };
            form.QueryContinueDrag += (s, e) => { if (FirstButton == null) FirstButton = ButtonIn(e); };
            // A program starts its drag from its button-down, once its thread has taken the press from its queue: the
            // drag loop reads the button from that thread's state, and a press still waiting there reads as let go.
            // (begun straight after mouse_event, the loop dropped at once on this form: 1 feedback, Hold never entered)
            form.MouseDown += (s, e) => {
                var mover = new Thread(() => {
                    Thread.Sleep(300);
                    for (int i = 1; i <= steps; i++) {
                        To(x1 + (x2 - x1) * i / steps, y1 + (y2 - y1) * i / steps);
                        Thread.Sleep(50);
                    }
                    To(x2 + 1, y2);
                    Thread.Sleep(150);
                    To(x2, y2);
                    let.WaitOne(15000);
                    mouse_event(4, 0, 0, 0, IntPtr.Zero);
                });
                mover.IsBackground = true;
                mover.Start();
                var data = new DataObject();
                data.SetData(DataFormats.UnicodeText, text);
                Began = true;
                effect = form.DoDragDrop(data, DragDropEffects.Copy | DragDropEffects.Move).ToString();
                mover.Join();
                form.Close();
            };
            form.Shown += (s, e) => {
                var press = new Thread(() => {
                    Thread.Sleep(150);
                    To(x1, y1);
                    Thread.Sleep(150);
                    mouse_event(2, 0, 0, 0, IntPtr.Zero);
                });
                press.IsBackground = true;
                press.Start();
            };
            Application.Run(form);
        });
        drag.IsBackground = true;
        drag.SetApartmentState(ApartmentState.STA);
        drag.Start();
    }

    // Lets the button go; what the place dropped on did (None when it refused). When the form never had the press, the
    // button goes up here and the form closes, so the step fails on its own words and nothing waits behind it.
    public static string End() {
        let.Set();
        if (!Began) {
            mouse_event(4, 0, 0, 0, IntPtr.Zero);
            var f = form;
            if (f != null && f.IsHandleCreated) { try { f.BeginInvoke(new Action(f.Close)); } catch (InvalidOperationException) { } }
        }
        drag.Join(20000);
        return effect;
    }
}
'@

# What the drag's picture says now, and whether a coral edge is drawn.
function Get-DragShow {
    Read-Page "({ say: document.querySelector('.l8-drag-say')?.textContent ?? null, edge: !!document.querySelector('.l8-drop'), drag: !!document.querySelector('.l8-drag') })"
}

# A probe of a drag from a list, as the page lives it (step « Échap during a drag », issue ee1831bc): the
# commands that take the marks out (drag_paths, how many paths it gave, not which; drag_out, the effect it
# gave back), the mouse's presses, moves and buttons, Échap, and the smoke's own marks, each at the page's
# time in ms. Nothing of the disk: no path, no name, no content.
# (Tauri's invoke and ipc cannot be replaced, defineProperty made them read-only: the probe listens where
# its custom protocol goes, window.fetch, and gives every answer back untouched; a promise of its own that
# failed would make Tauri give up that protocol for the rest of the run)
function Start-DragProbe {
    $probe = @'
(() => {
    const w = window;
    const now = () => Math.round(performance.now());
    if (!w.__smokeDrag) {
        const probe = { on: false, log: [], add: (line) => { if (probe.on && probe.log.length < 80) probe.log.push(now() + ' ' + line); } };
        w.__smokeDrag = probe;
        const fetch = w.fetch.bind(w);
        w.fetch = (input, init) => {
            const answer = fetch(input, init);
            let cmd = null;
            try {
                const last = new URL(typeof input === 'string' ? input : input.url).pathname.split('/').pop();
                if (last === 'drag_paths' || last === 'drag_out') cmd = last;
            } catch {}
            if (cmd === null) return answer;
            probe.add(cmd + ' asked');
            answer.then(
                (r) => r.clone().json().then(
                    (v) => probe.add(cmd + ' gave ' + (Array.isArray(v) ? v.length + ' paths' : String(v))),
                    () => probe.add(cmd + ' gave no JSON'),
                ),
                () => probe.add(cmd + ' failed'),
            ).catch(() => {});
            return answer;
        };
        for (const kind of ['mousedown', 'mousemove', 'mouseup']) {
            w.addEventListener(kind, (e) => probe.add(kind + ' buttons ' + e.buttons), true);
        }
        w.addEventListener('keydown', (e) => { if (e.key === 'Escape') probe.add('Escape'); }, true);
    }
    w.__smokeDrag.log.length = 0;
    w.__smokeDrag.on = true;
    return now();
})()
'@
    [void](Read-Page $probe)
}

# A mark of the smoke's own in the probe: what it is about to do or has seen.
function Add-DragMark([string]$What) { [void](Read-Page "window.__smokeDrag?.add($(ConvertTo-Json $What))") }

# The probe's lines, one string, the probe stopped; what went wrong reading it, rather than an error.
function Read-DragProbe {
    try { (Read-Page "(() => { const p = window.__smokeDrag; if (!p) return 'not installed'; p.on = false; return p.log.join('; ') })()") }
    catch { "not read: $_" }
}

# Explorer's window on $Path (Shell.Application knows them), opened if it is not.
function Open-Explorer([string]$Path) {
    $shell = New-Object -ComObject Shell.Application
    # (a window being closed is still listed a moment, without its HWND: it does not count)
    $find = { @($shell.Windows()) | Where-Object { try { $_.HWND -and $_.Document.Folder.Self.Path -eq $Path } catch { $false } } | Select-Object -First 1 }
    if (-not (& $find)) { Start-Process explorer.exe "`"$Path`"" }
    $w = Wait-Until "Explorer shows $Path" 15 $find
    [pscustomobject]@{ Com = $w; Window = [IntPtr][int64]$w.HWND }
}

# Closes the Explorer window Open-Explorer gave, and waits until the shell no longer lists it: the next Open-Explorer of the
# same folder would find it as it goes.
function Close-Explorer($Explorer) {
    $hwnd = $Explorer.Window.ToInt64()
    $Explorer.Com.Quit()
    $shell = New-Object -ComObject Shell.Application
    [void](Wait-Until 'Explorer closes' 10 { -not (@($shell.Windows()) | Where-Object { try { [int64]$_.HWND -eq $hwnd } catch { $false } }) })
}

# Where on the screen Explorer's item $Name has its middle (UI Automation).
function Get-ExplorerItem($Explorer, [string]$Name) {
    $root = [System.Windows.Automation.AutomationElement]::FromHandle($Explorer.Window)
    $is = [System.Windows.Automation.PropertyCondition]::new([System.Windows.Automation.AutomationElement]::NameProperty, $Name)
    $item = Wait-Until "Explorer shows « $Name »" 10 { $root.FindFirst([System.Windows.Automation.TreeScope]::Descendants, $is) }
    $r = $item.Current.BoundingRectangle
    [pscustomobject]@{ X = [int]($r.X + $r.Width / 2); Y = [int]($r.Y + $r.Height / 2) }
}

# Marks the rows named in the active pane, one by one with Insert.
function Set-Marks([string[]]$Names) {
    foreach ($n in $Names) {
        Set-Cursor $n
        $before = (Get-Tab).marked
        Send-Keys 'Insert'
        [void](Wait-Until "Insert marks « $n »" 5 { (Get-Tab).marked -eq $before + 1 })
    }
}

function Test-DragDrop([string]$Work) {
    $D = Join-Path $Work 'hold-glisser'
    $In = Join-Path $D 'cible'
    $E = Join-Path $Work 'hold-explorateur'
    New-Item -ItemType Directory -Force $In, $E | Out-Null
    foreach ($n in 'un', 'deux', 'trois') { [System.IO.File]::WriteAllText((Join-Path $D $n), "fichier $n") }
    $script:DndOpened = $false
    $list = '.hold-pane[data-pane="1"] .hold-list'
    $place = [Desk]::Inside($script:Window)

    Step 'a drag inside Hold moves the marks into the folder aimed at, its picture saying so; Ctrl Z undoes it (decisions 21, 22)' {
        Reset-Panes
        Send-Keys 'Tab'
        [void](Wait-Until 'the right pane is active' 5 { (Get-State).activePane -eq 1 })
        Invoke-SecondLaunch "`"$D`""
        Wait-Listed $D
        $script:DndOpened = $true
        Set-Marks 'un', 'deux'
        $from = Get-ScreenPoint $list 'un'
        $to = Get-ScreenPoint $list 'cible'
        Assert-HoldAt $from
        Assert-HoldAt $to
        [Drop]::Hold($from.X, $from.Y, $to.X, $to.Y, 12, $false)
        try {
            $show = Wait-Until 'the picture says where they go' 5 { $s = Get-DragShow; if ($s.say -eq 'Déplacerdans cible') { $s } }
            Assert-That $show.edge 'the folder aimed at has no coral edge'
            Save-Shot 'dnd-inside'
        }
        finally { [Drop]::Let($false) }
        [void](Wait-Until 'the two files go into « cible »' 10 { (Test-Path (Join-Path $In 'un')) -and (Test-Path (Join-Path $In 'deux')) })
        Assert-That (-not (Test-Path (Join-Path $D 'un'))) '« un » is still in its folder'
        Assert-That (-not (Get-DragShow).drag) 'the picture stays after the drop'
        Send-Keys 'Ctrl+Z'
        [void](Wait-Until 'Ctrl Z brings them back' 10 { (Test-Path (Join-Path $D 'un')) -and (Test-Path (Join-Path $D 'deux')) })
        # (the list too: the cursor goes to what the undo brought back as the watch brings it, which would move it under
        # the next step's Set-Cursor; `..`, cible, deux, trois, un)
        [void](Wait-Until 'the list shows them again, the cursor on one of them' 10 {
                $t = Get-Tab
                $t.rowCount -eq 5 -and $t.cursorName -in 'un', 'deux'
            })
    }

    Step 'Échap during a drag drops nothing' {
        Assert-That ((Get-Tab).path -eq $D) "the right pane is not in $D (it is at $((Get-Tab).path))"
        if ((Get-Tab).marked -eq 0) { Set-Marks 'un' }
        $from = Get-ScreenPoint $list 'un'
        $to = Get-ScreenPoint $list 'cible'
        Assert-HoldAt $from
        Assert-HoldAt $to
        # (the probe goes to the log every run: a red one shows where the drag stopped)
        Start-DragProbe
        try {
            Add-DragMark 'press sent'
            [Drop]::Hold($from.X, $from.Y, $to.X, $to.Y, 12, $false)
            Add-DragMark 'held on cible'
            try {
                [void](Wait-Until 'the picture is drawn' 5 { (Get-DragShow).drag })
                Add-DragMark 'picture drawn'
                [Desk]::Chord([int[]]@($KeyCodes['Escape']))
                [void](Wait-Until 'Échap takes the picture away' 5 { -not (Get-DragShow).drag })
                Add-DragMark 'picture gone'
            }
            finally { [Drop]::Let($false) }
        }
        finally { Write-Host "drag probe (Échap during a drag): $(Read-DragProbe)" }
        Start-Sleep -Milliseconds 800
        Assert-That (Test-Path (Join-Path $D 'un')) '« un » left its folder'
        Assert-That (-not (Test-Path (Join-Path $In 'un'))) '« un » went into « cible »'
    }

    Step 'a drop with the right button opens « Copier ici », « Déplacer ici »… with the left button''s in bold; « Copier ici » copies (decision 23)' {
        if ((Get-Tab).marked -eq 0) { Set-Marks 'un' }
        $count = (Get-Tab).marked
        $from = Get-ScreenPoint $list 'un'
        $to = Get-ScreenPoint $list 'cible'
        Assert-HoldAt $from
        Assert-HoldAt $to
        [Drop]::Hold($from.X, $from.Y, $to.X, $to.Y, 12, $true)
        [Drop]::Let($true)
        $menu = '.l8-drop-menu'
        [void](Wait-Until 'the menu opens' 5 { Read-Page "!!document.querySelector('$menu')" })
        $bold = Read-Page "document.querySelector('$menu .is-default')?.textContent"
        Assert-That ($bold -eq 'Déplacer ici') "the bold choice is « $bold »: on the same drive, the left button moves"
        Save-Shot 'dnd-menu'
        $copy = Get-ScreenPoint "$menu button"
        Assert-HoldAt $copy
        [Desk]::Click($copy.X, $copy.Y)
        [void](Wait-Until '« Copier ici » copies' 10 { Test-Path (Join-Path $In 'un') })
        Assert-That (Test-Path (Join-Path $D 'un')) '« Copier ici » moved « un »'
        Assert-That (-not (Read-Page "!!document.querySelector('$menu')")) "the menu stays ($count marked)"
    }

    Step 'a drag out to Explorer puts the file in its folder' {
        $x = Open-Explorer $E
        try {
            $screen = [Desk]::Screen()
            [Desk]::Place($x.Window, [int]($screen[0] / 2), 40, [int]($screen[0] / 2) - 20, $screen[1] - 120)
            [Desk]::Place($script:Window, 0, 0, [int]($screen[0] / 2), $screen[1] - 60)
            Assert-Front
            Send-Keys 'Ctrl+Shift+A'
            Set-Marks 'trois'
            $from = Get-ScreenPoint $list 'trois'
            $to = [pscustomobject]@{ X = [int]($screen[0] * 3 / 4); Y = [int]($screen[1] / 2) }
            Assert-HoldAt $from
            Assert-That ([Desk]::TopAt($to.X, $to.Y) -eq $x.Window) "Explorer is not under ($($to.X), $($to.Y))"
            [Drop]::Hold($from.X, $from.Y, $to.X, $to.Y, 16, $false)
            Save-Shot 'dnd-explorer'
            [Drop]::Let($false)
            [void](Wait-Until '« trois » goes to the folder Explorer shows' 10 { Test-Path (Join-Path $E 'trois') })
        }
        finally { Close-Explorer $x }
    }

    Step 'a drag from Explorer onto a folder of Hold puts the file there, its picture saying so' {
        $x = Open-Explorer $E
        try {
            $screen = [Desk]::Screen()
            [Desk]::Place($x.Window, [int]($screen[0] / 2), 40, [int]($screen[0] / 2) - 20, $screen[1] - 120)
            $from = Get-ExplorerItem $x 'trois'
            $to = Get-ScreenPoint $list 'cible'
            Assert-HoldAt $to
            [Drop]::Hold($from.X, $from.Y, $to.X, $to.Y, 16, $false)
            try {
                [void](Wait-Until 'the picture says where it goes' 5 { (Get-DragShow).say -eq 'Déplacerdans cible' })
                Save-Shot 'dnd-from-explorer'
            }
            finally { [Drop]::Let($false) }
            [void](Wait-Until '« trois » goes into « cible »' 10 { Test-Path (Join-Path $In 'trois') })
        }
        finally { Close-Explorer $x }
    }

    Step 'a text dragged from another program onto a folder of Hold is written there as Ctrl V writes it, its picture saying « Coller dans » (decisions 211 to 213)' {
        $screen = [Desk]::Screen()
        [Desk]::Place($script:Window, 0, 0, [int]($screen[0] / 2), $screen[1] - 60)
        Assert-Front
        Send-Keys 'Ctrl+Shift+A'
        $to = Get-ScreenPoint $list 'cible'
        Assert-HoldAt $to
        $from = [pscustomobject]@{ X = [int]($screen[0] * 3 / 4); Y = [int]($screen[1] / 2) }
        $before = @(Get-ChildItem -LiteralPath $In -Filter '*.txt').Count
        Write-Host "TextDrag probe: a drag begun straight after the press read the button as « $([TextDrag]::Probe($from.X, $from.Y)) »"
        Assert-That (@(Get-ChildItem -LiteralPath $In -Filter '*.txt').Count -eq $before) 'the probe dropped something'
        [TextDrag]::Begin('bonjour du navigateur', $from.X, $from.Y, $to.X, $to.Y, 16)
        $effect = $null
        try {
            try { $show = Wait-Until 'the picture says it pastes' 8 { $s = Get-DragShow; if ($s.say -eq 'Collerdans cible') { $s } } }
            catch {
                # (what the page and the drag show when it fails: the cause, for the next run)
                $s = Get-DragShow
                Write-Host "TextDrag at its failure: the page's picture says « $($s.say) », picture drawn $($s.drag), coral edge $($s.edge); the drag began $([TextDrag]::Began), feedbacks from the target $([TextDrag]::Feedbacks), last effect « $([TextDrag]::LastEffect) », the loop first read the button as « $([TextDrag]::FirstButton) »"
                throw
            }
            Assert-That $show.edge 'the folder aimed at has no coral edge'
            Save-Shot 'dnd-text'
        }
        finally { $effect = [TextDrag]::End() }
        Assert-That ($effect -eq 'Copy') "the drop's effect is « $effect »"
        $made = Wait-Until 'a « Texte collé » file comes into « cible »' 10 {
            Get-ChildItem -LiteralPath $In -Filter 'Texte coll*.txt' | Select-Object -First 1
        }
        Assert-That (@(Get-ChildItem -LiteralPath $In -Filter '*.txt').Count -eq $before + 1) 'more than one file was written'
        $text = [System.IO.File]::ReadAllText($made.FullName)
        Assert-That ($text -eq 'bonjour du navigateur') "the file holds « $text »"
        Remove-Item -LiteralPath $made.FullName
    }

    Step 'a drag out to the Desktop puts the file there' {
        $desk = [Environment]::GetFolderPath('Desktop')
        $made = Join-Path $desk 'deux'
        # (the runner's Desktop: nothing of its own is touched, only the file this drop makes)
        Assert-That (-not (Test-Path $made)) "the Desktop already has « deux »: nothing is dropped over it"
        $screen = [Desk]::Screen()
        [Desk]::Place($script:Window, 0, 0, [int]($screen[0] / 2), $screen[1] - 60)
        Assert-Front
        Send-Keys 'Ctrl+Shift+A'
        Set-Marks 'deux'
        $from = Get-ScreenPoint $list 'deux'
        $to = [pscustomobject]@{ X = $screen[0] - 80; Y = [int]($screen[1] / 2) }
        $top = [Drop]::Class([Desk]::TopAt($to.X, $to.Y))
        Assert-That ($top -in 'Progman', 'WorkerW') "the Desktop is not under ($($to.X), $($to.Y)): « $top » is"
        Assert-HoldAt $from
        try {
            [Drop]::Hold($from.X, $from.Y, $to.X, $to.Y, 16, $false)
            [Drop]::Let($false)
            [void](Wait-Until '« deux » goes to the Desktop' 10 { Test-Path $made })
            Save-Shot 'dnd-desktop'
        }
        finally { Remove-Item -ErrorAction Ignore $made }
    }

    Step 'a drag out to a new mail of Outlook attaches the file (when Outlook is installed)' {
        if (-not [type]::GetTypeFromProgID('Outlook.Application')) {
            Write-Host 'Outlook is not installed on this machine: not checked'
            return
        }
        $outlook = New-Object -ComObject Outlook.Application
        $mail = $outlook.CreateItem(0)
        $mail.Subject = 'hold-smoke-glisser'
        $mail.Display()
        try {
            $w = Wait-Until 'the mail opens' 15 { Get-Process OUTLOOK -ErrorAction Ignore | Where-Object { $_.MainWindowTitle -like 'hold-smoke-glisser*' } | Select-Object -First 1 }
            $screen = [Desk]::Screen()
            [Desk]::Place($w.MainWindowHandle, [int]($screen[0] / 2), 40, [int]($screen[0] / 2) - 20, $screen[1] - 120)
            [Desk]::Place($script:Window, 0, 0, [int]($screen[0] / 2), $screen[1] - 60)
            Assert-Front
            Send-Keys 'Ctrl+Shift+A'
            Set-Marks 'un'
            $from = Get-ScreenPoint $list 'un'
            $to = [pscustomobject]@{ X = [int]($screen[0] * 3 / 4); Y = [int]($screen[1] * 2 / 3) }
            Assert-HoldAt $from
            Assert-That ([Desk]::TopAt($to.X, $to.Y) -eq $w.MainWindowHandle) "the mail is not under ($($to.X), $($to.Y))"
            [Drop]::Hold($from.X, $from.Y, $to.X, $to.Y, 16, $false)
            [Drop]::Let($false)
            [void](Wait-Until 'the mail has « un » attached' 15 { $mail.Attachments.Count -ge 1 })
            Save-Shot 'dnd-outlook'
        }
        finally { $mail.Close(1) }
    }

    # (Hold's window where it was, and its tab closed again whatever failed: the next checks count the tabs)
    [Desk]::Place($script:Window, $place.Left, $place.Top, $place.Right - $place.Left, $place.Bottom - $place.Top)
    if ($script:DndOpened) {
        try {
            $s = Get-State
            if ($s.activePane -ne 1) { Send-Keys 'Tab'; [void](Wait-Until 'the right pane is active' 5 { (Get-State).activePane -eq 1 }) }
            Send-Keys 'Ctrl+Shift+A'
            $t = (Get-State).panes[1]
            if (@($t.tabs).Count -gt 1 -and $t.tab.path -in $D, $In) {
                $n = @($t.tabs).Count
                Send-Keys 'Ctrl+W'
                [void](Wait-Until 'the tab of the right pane closes' 5 { @((Get-State).panes[1].tabs).Count -eq $n - 1 })
            }
        }
        catch { Write-Host "the drag and drop's tab: $_" }
    }
}
