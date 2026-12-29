# The mouse (decisions 143 and 144): its side buttons go back and forward in the pane under the pointer, and a left drag
# marks the rows it crosses. Real presses, on a folder of its own in the right pane. Dot-sourced by smoke.ps1.
#
# Ctrl held during a drag is not driven here: the page's tests cover it (lib/dragSelect.test.ts).

# Where on the screen the page's element $Selector has its middle, or the row named $Row in it; $Across: at this share of
# its width instead.
function Get-ScreenPoint([string]$Selector, [string]$Row, [double]$Across = 0.5) {
    $r = Read-Page @"
(() => {
    const box = document.querySelector('$Selector');
    const name = $(ConvertTo-Json $Row);
    const e = name ? [...(box?.querySelectorAll('[role="option"]') ?? [])].find((o) => o.querySelector('.hold-row-name')?.textContent === name) : box;
    if (!e) return null;
    const r = e.getBoundingClientRect();
    return { x: r.x, y: r.y + r.height / 2, w: r.width, s: devicePixelRatio };
})()
"@
    if (-not $r) { throw "nothing in the page is « $Selector » $(if ($Row) { "with the row « $Row »" })" }
    $o = [Desk]::Client($script:Window)
    [pscustomobject]@{ X = [int]($o.X + ($r.x + $r.w * $Across) * $r.s); Y = [int]($o.Y + $r.y * $r.s) }
}

# A real press reaches what is under the pointer: Hold's window, in front, and nothing over it.
function Assert-HoldAt($At) {
    Assert-Front
    $top = [Desk]::TopAt($At.X, $At.Y)
    Assert-That ($top -eq $script:Window) "at ($($At.X), $($At.Y)) the screen shows « $([Desk]::Title($top)) », not Hold"
}

# The names of the right pane's marked rows, as the page draws them.
function Get-MarkedNames {
    @(Read-Page "[...document.querySelectorAll('.hold-pane[data-pane=`"1`"] [role=`"option`"][aria-selected=`"true`"]')].map((o) => o.querySelector('.hold-row-name')?.textContent ?? '')")
}

function Test-Mouse([string]$Work) {
    $M = Join-Path $Work 'hold-souris'
    $In = Join-Path $M 'dedans'
    New-Item -ItemType Directory -Force $In | Out-Null
    foreach ($n in 1..12) { [System.IO.File]::WriteAllText((Join-Path $In ('f{0:D2}' -f $n)), "fichier $n") }
    $script:MouseOpened = $false
    $list = '.hold-pane[data-pane="1"] .hold-list'

    Step 'the mouse''s side buttons go back and forward in the pane under the pointer, which becomes active (decision 143)' {
        Reset-Panes
        Send-Keys 'Tab'
        [void](Wait-Until 'the right pane is active' 5 { (Get-State).activePane -eq 1 })
        Invoke-SecondLaunch "`"$M`""
        Wait-Listed $M
        $script:MouseOpened = $true
        Set-Cursor 'dedans'
        Send-Keys 'Enter'
        Wait-Listed $In
        Send-Keys 'Tab'
        [void](Wait-Until 'the left pane is active' 5 { (Get-State).activePane -eq 0 })
        $page = Read-Page 'location.href'
        $at = Get-ScreenPoint $list
        Assert-HoldAt $at
        [Desk]::SideButton($at.X, $at.Y, 1)
        [void](Wait-Until 'XButton1 goes back in the right pane, now active' 5 { $s = Get-State; $s.activePane -eq 1 -and $s.panes[1].tab.path -eq $M })
        Save-Shot 'mouse-back'
        $at = Get-ScreenPoint $list
        Assert-HoldAt $at
        [Desk]::SideButton($at.X, $at.Y, 2)
        [void](Wait-Until 'XButton2 goes forward again' 5 { (Get-State).panes[1].tab.path -eq $In })
        Assert-That ((Get-State).panes[0].tab.path -eq $F.Left) "the left pane went to $((Get-State).panes[0].tab.path)"
        # (the WebView did nothing of its own with the buttons: the page is the one it was)
        Assert-That ((Read-Page 'location.href') -eq $page) 'the page left its address'
    }

    Step 'a left drag marks the rows it crosses; from a marked row it marks nothing (decision 144)' {
        Assert-That ((Get-Tab).path -eq $In) "the right pane is not in $In (it is at $((Get-Tab).path))"
        $from = Get-ScreenPoint $list 'f02'
        $to = Get-ScreenPoint $list 'f05'
        Assert-HoldAt $from
        Assert-HoldAt $to
        [Desk]::Drag($from.X, $from.Y, $to.X, $to.Y, 8)
        [void](Wait-Until 'the drag marks four rows' 5 { (Get-Tab).marked -eq 4 })
        [void](Wait-Until 'the page draws them' 5 { ((Get-MarkedNames) -join ',') -eq 'f02,f03,f04,f05' })
        Assert-That ((Get-Tab).cursorName -eq 'f05') "the cursor is on « $((Get-Tab).cursorName) »"
        Save-Shot 'mouse-drag'
        # from a marked row: a drag and drop (PR 15), let go on a file of the same folder, where the entries already
        # are: refused without words (decision 149), nothing moves and the marks stay (dnd.ps1 drives the rest)
        $from = Get-ScreenPoint $list 'f03'
        $to = Get-ScreenPoint $list 'f09'
        Assert-HoldAt $from
        [Desk]::Drag($from.X, $from.Y, $to.X, $to.Y, 8)
        Start-Sleep -Milliseconds 600
        Assert-That ((Get-Tab).marked -eq 4) "a drag from a marked row left $((Get-Tab).marked) rows marked"
        Assert-That (((Get-MarkedNames) -join ',') -eq 'f02,f03,f04,f05') "the marked rows are $((Get-MarkedNames) -join ', ')"
        Send-Keys 'Ctrl+Shift+A'
        [void](Wait-Until 'Ctrl Maj A unmarks them' 5 { (Get-Tab).marked -eq 0 })
    }

    # (the tab, closed again whatever failed: the next checks count the tabs)
    if ($script:MouseOpened) {
        try {
            $s = Get-State
            if ($s.activePane -ne 1) { Send-Keys 'Tab'; [void](Wait-Until 'the right pane is active' 5 { (Get-State).activePane -eq 1 }) }
            $t = (Get-State).panes[1]
            if (@($t.tabs).Count -gt 1 -and $t.tab.path -in $M, $In) {
                $n = @($t.tabs).Count
                Send-Keys 'Ctrl+W'
                [void](Wait-Until 'the tab of the right pane closes' 5 { @((Get-State).panes[1].tabs).Count -eq $n - 1 })
            }
        }
        catch { Write-Host "the mouse's tab: $_" }
    }
}
