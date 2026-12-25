# An agent on the Hold that runs: a small MCP client over the stdin and stdout of hold-mcp.exe,
# the way Claude Code launches it. Dot-sourced by smoke.ps1.

$script:Agent = $null
$script:OtherWindow = $null
$script:AgentCall = 0
# the copy that waits on a taken name, and the window's place: the checks put both back
$script:Clashing = $null
$script:AgentPlace = $null

# $Environment: variables of its own.
function Start-Agent([string]$Program, [string]$Name, [hashtable]$Environment = @{}) {
    $utf8 = [System.Text.UTF8Encoding]::new($false)
    $start = [System.Diagnostics.ProcessStartInfo]::new($Program)
    $start.UseShellExecute = $false
    $start.CreateNoWindow = $true
    $start.RedirectStandardInput = $true
    $start.RedirectStandardOutput = $true
    $start.StandardInputEncoding = $utf8
    $start.StandardOutputEncoding = $utf8
    foreach ($e in $Environment.GetEnumerator()) { $start.Environment[$e.Key] = $e.Value }
    $script:Agent = [System.Diagnostics.Process]::Start($start)
    $client = @{ protocolVersion = '2025-06-18'; capabilities = @{}; clientInfo = @{ name = $Name; version = '1' } }
    [void](Invoke-Agent 'initialize' $client)
    $script:Agent.StandardInput.WriteLine('{"jsonrpc":"2.0","method":"notifications/initialized"}')
    $script:Agent.StandardInput.Flush()
}

# (its stdin closed is how a client leaves it)
function Stop-Agent {
    if (-not $script:Agent) { return }
    $agent = $script:Agent
    $script:Agent = $null
    try { $agent.StandardInput.Close() } catch { Write-Host "hold-mcp's stdin: $_" }
    if (-not $agent.WaitForExit(10000)) {
        $agent.Kill()
        throw 'hold-mcp.exe still runs 10 s after its client left'
    }
}

function Invoke-Agent([string]$Method, $Params) {
    $id = ++$script:AgentCall
    $ask = @{ jsonrpc = '2.0'; id = $id; method = $Method; params = $Params } | ConvertTo-Json -Depth 8 -Compress
    if (-not $script:Agent.StandardInput.WriteLineAsync($ask).Wait(30000)) { throw "hold-mcp does not read $Method within 30 s" }
    while ($true) {
        $line = $script:Agent.StandardOutput.ReadLineAsync()
        if (-not $line.Wait(30000)) { throw "hold-mcp does not answer $Method within 30 s" }
        if ($null -eq $line.Result) { throw "hold-mcp ended at $Method" }
        $answer = $line.Result | ConvertFrom-Json -Depth 50
        if (-not $answer.PSObject.Properties['id'] -or $answer.id -ne $id) { continue }
        if ($answer.PSObject.Properties['error']) { throw "$Method : $($answer.error.message)" }
        return $answer.result
    }
}

# What a tool answers, as it says it; its refusal stops the check.
function Invoke-AgentText([string]$Name, $Arguments = @{}) {
    $result = Invoke-Agent 'tools/call' @{ name = $Name; arguments = $Arguments }
    $text = $result.content[0].text
    if ($result.PSObject.Properties['isError'] -and $result.isError) { throw "the tool $Name says: $text" }
    $text
}

# The same, read from its JSON (cancel answers a sentence).
function Invoke-AgentTool([string]$Name, $Arguments = @{}) { Invoke-AgentText $Name $Arguments | ConvertFrom-Json -Depth 50 }

# The operation $Id as the agent sees it, once it is $State.
function Wait-AgentOperation([int]$Id, [string]$State) {
    Wait-Until "the agent's operation $Id is « $State »" 30 {
        $op = Invoke-AgentTool 'operation' @{ operation = $Id; wait_s = 0 }
        if ($op.state -eq $State) { $op }
    }
}

# What an agent must never change: the panes with their tabs, cursors and marks, and what has
# the keyboard.
function Get-Place {
    $s = Get-State
    $panes = @($s.panes | ForEach-Object {
            "$($_.tabs.Count) tabs, $($_.tab.path), cursor $($_.tab.cursor), $($_.tab.marked) marked, « $($_.tab.filter) »"
        })
    $has = Read-Page "(document.activeElement?.tagName ?? '') + '.' + (document.activeElement?.className ?? '')"
    "$($s.activePane) | $($panes -join ' | ') | $has"
}

function Test-Panel { Read-Page "!!document.querySelector('.hold-agents')" }

# The panel, opened by a real Ctrl Maj J unless it is there already.
function Open-Panel {
    if (Test-Panel) { return }
    Send-Keys 'Ctrl+Shift+J'
    [void](Wait-Until 'Ctrl Maj J opens the panel, which takes the keyboard' 5 {
            Read-Page "!!document.activeElement?.closest('.hold-agents')"
        })
}

function Close-Panel {
    if (-not (Test-Panel)) { return }
    Send-Keys 'Escape'
    [void](Wait-Until 'Échap closes the panel' 5 { -not (Test-Panel) })
}

# From the panel, whose cursor starts on what waits for an answer: Entrée is « Répondre ».
function Open-Question([string]$Kind) {
    Close-Panel
    Open-Panel
    Send-Keys 'Enter'
    [void](Wait-Until "Entrée on the row opens its question « $Kind »" 5 { (Get-State).ops.question.kind -eq $Kind })
}

function Get-AgentRow([string]$Title) {
    (Get-State).agents.agents | ForEach-Object ops | Where-Object { $_.title.StartsWith($Title) } | Select-Object -First 1
}

# Where on the screen the button that the page's $Find gives is, once it has kept its place for 700 ms: the lines of the
# panel move as operations start and end, and « Arrêter », « Annuler » and the red button wait 500 ms.
function Wait-Still([string]$Find, [string]$What) {
    $was = $null
    $since = [System.Diagnostics.Stopwatch]::StartNew()
    $all = [System.Diagnostics.Stopwatch]::StartNew()
    while ($all.ElapsedMilliseconds -lt 15000) {
        $r = Read-Page @"
(() => {
    const button = $Find;
    if (!button) return null;
    const middle = () => { const r = button.getBoundingClientRect(); return { x: r.x + r.width / 2, y: r.y + r.height / 2, s: devicePixelRatio }; };
    const at = middle();
    if (button.contains(document.elementFromPoint(at.x, at.y))) return at;
    button.scrollIntoView({ block: 'center' });
    return middle();
})()
"@
        if (-not $r -or -not $was -or [math]::Abs($r.x - $was.x) -gt 1 -or [math]::Abs($r.y - $was.y) -gt 1) {
            $was = $r
            $since.Restart()
        }
        elseif ($since.ElapsedMilliseconds -ge 700) {
            Assert-Front
            $o = [Desk]::Client($script:Window)
            return @{ X = [int]($o.X + $r.x * $r.s); Y = [int]($o.Y + $r.y * $r.s); Page = $r }
        }
        Start-Sleep -Milliseconds 50
    }
    throw "no button $What that keeps its place"
}

function Invoke-Found([string]$Find, [string]$What) {
    $at = Wait-Still $Find $What
    [Desk]::Click($at.X, $at.Y)
}

# A double click on $Find whose second click comes once $Then is drawn under the pointer. Gives the milliseconds between
# the two; $null, without a second click, when $Then came too late for Windows to call it a double click.
function Invoke-DoubleClick([string]$Find, [string]$What, [string]$Then) {
    $at = Wait-Still $Find $What
    $most = [Desk]::GetDoubleClickTime() - 50
    $between = $null
    [Desk]::Point($at.X, $at.Y)
    $clock = [System.Diagnostics.Stopwatch]::StartNew()
    [Desk]::Press()
    while ($clock.ElapsedMilliseconds -lt $most) {
        if (-not (Read-Page "!!$($Then)?.contains(document.elementFromPoint($([string]::Format([cultureinfo]::InvariantCulture, '{0}, {1}', $at.Page.x, $at.Page.y))))")) { continue }
        # (laid out: two frames more for the screen)
        Start-Sleep -Milliseconds 40
        if ($clock.ElapsedMilliseconds -lt $most) {
            $between = $clock.ElapsedMilliseconds
            [Desk]::Press()
        }
        break
    }
    Start-Sleep -Milliseconds 100
    [Desk]::Point(0, 0)
    $between
}

# Clicks the button $Label of the panel's row whose operation's title, in the snapshot, begins with $Title.
function Invoke-RowButton([string]$Title, [string]$Label) {
    Invoke-Found (Get-RowButton $Title $Label) "« $Label » on a row « $Title »"
}

# What finds it in the page: the row of that operation (its `data-op`), its button by its name. The row shows the
# operation's `action`, after the agent's name, not its `title`: the snapshot says which row it is.
function Get-RowButton([string]$Title, [string]$Label) {
    $ids = @((Get-State).agents.agents | ForEach-Object ops | Where-Object { $_.title.StartsWith($Title) } | ForEach-Object id)
    if ($ids.Count -eq 0) { throw "no operation « $Title » in the snapshot" }
    Get-OpButton $ids $Label
}

# The button $Label of the first panel's row, from the top, of the operations $Ids, that has one: its text, or, for a
# button drawn as an icon (« Montrer dans Hold », « Annuler » once ended), its accessible name. (In the panel's order, the
# latest first: an earlier check's operation of the same title is lower, over other rows of the panes.)
function Get-OpButton([int[]]$Ids, [string]$Label) {
    @"
(() => {
    const ids = new Set($(ConvertTo-Json -Compress @($Ids | ForEach-Object { "$_" })));
    const named = (b) => (b.getAttribute('aria-label') ?? b.textContent) === $(ConvertTo-Json $Label);
    for (const row of document.querySelectorAll('.hold-agents [data-op]')) {
        if (!ids.has(row.dataset.op)) continue;
        const button = [...row.querySelectorAll('button')].find(named);
        if (button) return button;
    }
    return undefined;
})()
"@
}

# Clicks the button $Label of the window that asks.
function Invoke-WindowButton([string]$Label) { Invoke-Found (Get-WindowButton $Label) "« $Label » in the window" }

# What finds it in the page.
function Get-WindowButton([string]$Label) {
    "[...document.querySelectorAll('[aria-modal=true] button')].find((b) => b.innerText.trim() === $(ConvertTo-Json $Label))"
}

# The middle of the button that the page's $Find gives, and its edges, in the page's pixels; `w` and `h` are the page's
# width and height.
function Get-Button([string]$Find, [string]$What) {
    $r = Read-Page @"
(() => {
    const r = $($Find)?.getBoundingClientRect();
    return r ? { x: r.x + r.width / 2, y: r.y + r.height / 2, left: r.left, right: r.right, top: r.top, bottom: r.bottom, w: innerWidth, h: innerHeight, s: devicePixelRatio } : null;
})()
"@
    if (-not $r) { throw "no button $What" }
    $r
}

# Gives the window the height at which the red button of the question of the row $Title is drawn where the row has
# « Répondre »: the second click of a double click falls on it. Fails if none does.
function Set-RedUnderAnswer([string]$Title) {
    $answer = Get-RowButton $Title 'Répondre'
    $red = Get-WindowButton 'Supprimer définitivement'
    for ($try = 0; $try -lt 4; $try++) {
        Open-Panel
        Invoke-RowButton $Title 'Répondre'
        [void](Wait-Until 'the question opens' 5 { (Get-State).ops.question.kind -eq 'delete' })
        [void](Wait-Until 'its red button is drawn' 5 { Read-Page "!!$red" })
        # (the row is still there, behind the question)
        $row = Get-Button $answer '« Répondre »'
        $button = Get-Button $red 'red'
        Send-Keys 'Escape'
        [void](Wait-Until 'Échap leaves the question' 5 { -not (Get-State).ops.question })
        # (some pixels inside, for a click rounded to the pixel)
        $across = $row.x -gt $button.left + 4 -and $row.x -lt $button.right - 4
        $down = $row.y -gt $button.top + 4 -and $row.y -lt $button.bottom - 4
        if ($across -and $down) { return }
        # the row keeps its place from the top, the question is in the middle: in height it moves by half
        $byY = if ($down) { 0 } else { [int](2 * ($row.y - $button.y) * $row.s) }
        # « Répondre » is at the panel's right, which follows the window's right edge; the question, in the middle, moves by
        # half of it: in width the gap closes by half
        $byX = if ($across) { 0 } else { [int](-2 * ($row.x - $button.x) * $row.s) }
        $r = [Desk+RECT]::new()
        [void][Desk]::GetWindowRect($script:Window, [ref]$r)
        [Desk]::Place($script:Window, $r.Left, $r.Top, $r.Right - $r.Left + $byX, $r.Bottom - $r.Top + $byY)
        # (a window already at its smallest does not change: the throw below says where the two were)
        try { [void](Wait-Until 'the page has another size' 5 { (Read-Page 'innerHeight') -ne $row.h -or (Read-Page 'innerWidth') -ne $row.w }) }
        catch { break }
        Start-Sleep -Milliseconds 300
    }
    throw "the red button cannot be put under « Répondre »: $($row | ConvertTo-Json -Compress) and $($button | ConvertTo-Json -Compress)"
}

# After each check, passed or not, so that the next one starts from the same place: no question, no panel, nothing of the
# agent's waiting or under way, the left pane on its folder, the window's size. $KeepWork leaves the operations.
function Reset-Agents([switch]$KeepWork) {
    if ($script:AgentPlace) {
        $r = $script:AgentPlace
        [Desk]::Place($script:Window, $r.Left, $r.Top, $r.Right - $r.Left, $r.Bottom - $r.Top)
    }
    if ($script:Agent -and -not $KeepWork) {
        $live = { @((Get-State).agents.agents | ForEach-Object ops | Where-Object { $_.state -in 'approval', 'asking', 'running', 'waiting' }) }
        foreach ($op in & $live) {
            try { [void](Invoke-AgentText 'cancel' @{ operation = $op.id }) } catch { Write-Host "operation $($op.id): $_" }
        }
        [void](Wait-Until 'nothing of the agent is waiting or under way' 60 { (& $live).Count -eq 0 })
    }
    Reset-Panes
}

# A check that leaves nothing behind (its failure's picture is taken before).
function AgentStep([string]$Name, [scriptblock]$Body, [switch]$KeepWork) {
    Step $Name $Body
    # (a failed check of its own: the next ones do not start from where they should)
    try { Reset-Agents -KeepWork:$KeepWork }
    catch {
        $why = $_
        Step "put back after « $Name »" { throw $why }
    }
}

# The whole pass: $Work gets a folder of its own, neither pane shows it.
function Test-Agents([string]$Program, [string]$Work) {
    $A = Join-Path $Work 'agent'
    $To = Join-Path $A 'copies'
    New-Item -ItemType Directory -Force $A, $To | Out-Null
    foreach ($name in 'un.txt', 'deux.txt', 'pris.txt', 'jeter-1.txt', 'jeter-2.txt', 'jeter-3.txt') {
        [System.IO.File]::WriteAllText((Join-Path $A $name), $name)
    }
    [System.IO.File]::WriteAllText((Join-Path $To 'pris.txt'), 'ancien')
    $place = [Desk+RECT]::new()
    [void][Desk]::GetWindowRect($script:Window, [ref]$place)
    $script:AgentPlace = $place
    # (what a check needs from one before it, made again if that one failed)
    $script:StartClash = {
        if ($script:Clashing -and (Invoke-AgentTool 'operation' @{ operation = $script:Clashing; wait_s = 0 }).state -eq 'waiting_for_the_person') { return }
        $script:Clashing = (Invoke-AgentTool 'copy' @{ sources = @(Join-Path $A 'pris.txt'); folder = $To }).operation
        [void](Wait-AgentOperation $script:Clashing 'waiting_for_the_person')
    }
    $script:MakeCopies = {
        if (@((Get-State).agents.agents | ForEach-Object ops | Where-Object { $_.canUndo -and $_.title.StartsWith('Copier 2') })) { return }
        Remove-Item -ErrorAction Ignore (Join-Path $To 'un.txt'), (Join-Path $To 'deux.txt')
        $op = Invoke-AgentTool 'copy' @{ sources = @((Join-Path $A 'un.txt'), (Join-Path $A 'deux.txt')); folder = $To }
        [void](Wait-AgentOperation $op.operation 'done')
    }
    $third = Join-Path $A 'jeter-3.txt'
    $doomed = @('jeter-1.txt', 'jeter-2.txt' | ForEach-Object { Join-Path $A $_ })

    AgentStep 'no agent: no indicator' {
        Reset-Panes
        Assert-That (-not (Read-Page "!!document.querySelector('.hold-agents-chip')")) 'the indicator shows before any agent came'
    }
    AgentStep 'an agent connects: the indicator, nothing else moves' {
        $before = Get-Place
        Start-Agent $Program 'agent de fumée'
        Assert-That ((Invoke-AgentTool 'status').panes.Count -eq 2) 'status does not give the two panes'
        # (no logo of Hold's for this name: the chip shows its initials, and only them)
        [void](Wait-Until 'the indicator is there' 5 { (Read-Page "[...document.querySelectorAll('.hold-agents-chip .hold-agents-face')].map((e) => e.textContent).join('|')") -eq 'AD' })
        Save-Shot 'agents-indicator'
        Assert-That ((Get-State).agents.agents[0].name -eq 'agent de fumée') 'the panel does not have its name'
        Assert-That ((Get-Place) -eq $before) "the agent moved something: $before, then $(Get-Place)"
    }
    AgentStep 'the agent copies in the background' {
        $before = Get-Place
        $op = Invoke-AgentTool 'copy' @{ sources = @((Join-Path $A 'un.txt'), (Join-Path $A 'deux.txt')); folder = $To }
        [void](Wait-AgentOperation $op.operation 'done')
        Assert-That ((Read-File (Join-Path $To 'un.txt')) -eq 'un.txt') 'un.txt was not copied'
        Assert-That ((Read-File (Join-Path $To 'deux.txt')) -eq 'deux.txt') 'deux.txt was not copied'
        Assert-That ((Get-Place) -eq $before) "the copy moved something: $before, then $(Get-Place)"
    }
    AgentStep 'Ctrl Maj J opens the panel and closes it, no developer tools' {
        Close-Panel
        Open-Panel
        Save-Shot 'agents-panel'
        # (the WebView's own Ctrl Maj J opens a window of its own)
        Start-Sleep -Seconds 1
        $front = [Desk]::GetForegroundWindow()
        Assert-That ($front -eq $script:Window) "« $([Desk]::Title($front)) » came to the front"
        $tools = @(Get-WebViews | ForEach-Object { [Desk]::Windows($_.ProcessId) } | Where-Object { $_[4] -match 'DevTools' })
        Assert-That ($tools.Count -eq 0) 'the developer tools opened'
        Send-Keys 'Ctrl+Shift+J'
        [void](Wait-Until 'Ctrl Maj J closes the panel' 5 { -not (Test-Panel) })
    }
    AgentStep 'a taken name waits for the person: nothing opens, nothing is replaced' {
        $before = Get-Place
        & $script:StartClash
        [void](Wait-Until 'the indicator says it' 5 { (Get-Text '.hold-agents-words') -eq '1 demande' })
        Save-Shot 'agents-question-waits'
        Assert-That (-not (Get-State).ops.question) 'the question opened by itself'
        Assert-That ((Get-Place) -eq $before) "the question moved something: $before, then $(Get-Place)"
        Assert-That ((Read-File (Join-Path $To 'pris.txt')) -eq 'ancien') 'the file was replaced without an answer'
    } -KeepWork
    AgentStep 'its question opened from the panel, left with Échap: it still waits' {
        & $script:StartClash
        Open-Question 'conflict'
        Save-Shot 'agents-conflict'
        Send-Keys 'Escape'
        [void](Wait-Until 'Échap leaves the question' 5 { -not (Get-State).ops.question })
        [void](Wait-AgentOperation $script:Clashing 'waiting_for_the_person')
        Assert-That ((Get-State).agents.asking -eq 1) 'the indicator lost the question'
    } -KeepWork
    AgentStep 'its question answered « Ignorer »: the file there stays' {
        & $script:StartClash
        Open-Question 'conflict'
        [void](Wait-Until '« Ignorer » has the keyboard' 5 { (Get-Focused) -eq 'Ignorer' })
        Send-Keys 'Enter'
        [void](Wait-AgentOperation $script:Clashing 'done_with_items_left_out')
        Assert-That ((Read-File (Join-Path $To 'pris.txt')) -eq 'ancien') 'the file was replaced'
        Close-Panel
    }
    AgentStep 'a permanent deletion asked, Entrée: refused, the files stay' {
        foreach ($path in $doomed) { [System.IO.File]::WriteAllText($path, 'jeter') }
        $op = (Invoke-AgentTool 'delete_permanently' @{ paths = $doomed }).operation
        [void](Wait-AgentOperation $op 'waiting_for_the_person')
        Open-Question 'delete'
        [void](Wait-Until '« Refuser » has the keyboard' 5 { (Get-Focused) -eq 'Refuser' })
        Save-Shot 'agents-delete'
        $shown = Get-Text '.hold-agents-paths li'
        foreach ($path in $doomed) { Assert-That ($shown.Contains($path)) "the window does not show $path" }
        Assert-That (@($doomed | Where-Object { -not (Test-Path $_) }).Count -eq 0) 'a file went before the answer'
        Send-Keys 'Enter'
        [void](Wait-AgentOperation $op 'refused')
        Assert-That (@($doomed | Where-Object { -not (Test-Path $_) }).Count -eq 0) 'a file went although it was refused'
        Close-Panel
    }
    AgentStep 'asked again, Tab to the red button: these two files go, nothing else' {
        foreach ($path in $doomed) { [System.IO.File]::WriteAllText($path, 'jeter') }
        $op = (Invoke-AgentTool 'delete_permanently' @{ paths = $doomed }).operation
        [void](Wait-AgentOperation $op 'waiting_for_the_person')
        Open-Question 'delete'
        [void](Wait-Until '« Refuser » has the keyboard' 5 { (Get-Focused) -eq 'Refuser' })
        Send-Keys 'Tab'
        [void](Wait-Until 'Tab goes to « Supprimer définitivement »' 5 { (Get-Focused) -eq 'Supprimer définitivement' })
        # (the red button waits 500 ms once its window is drawn)
        Start-Sleep -Milliseconds 800
        Send-Keys 'Enter'
        [void](Wait-AgentOperation $op 'done')
        $left = @(Get-ChildItem -File $A | ForEach-Object Name | Sort-Object)
        Assert-That (($left -join '|') -eq 'deux.txt|jeter-3.txt|pris.txt|un.txt') "left in the folder: $($left -join ', ')"
        Close-Panel
    }
    AgentStep 'a double click on « Répondre » deletes nothing; a click on the red button after its delay does' {
        $op = (Invoke-AgentTool 'delete_permanently' @{ paths = @($third) }).operation
        [void](Wait-AgentOperation $op 'waiting_for_the_person')
        # (two requests more, above its row, the latest first: a row in the panel is 86 px high, the second one is still too
        # high for the red button of the window at its smallest, 420 px)
        $fourth = Join-Path $A 'jeter-4.txt'
        [System.IO.File]::WriteAllText($fourth, 'jeter-4.txt')
        $above = (Invoke-AgentTool 'delete_permanently' @{ paths = @($fourth) }).operation
        [void](Wait-AgentOperation $above 'waiting_for_the_person')
        $fifth = Join-Path $A 'jeter-5.txt'
        [System.IO.File]::WriteAllText($fifth, 'jeter-5.txt')
        $top = (Invoke-AgentTool 'delete_permanently' @{ paths = @($fifth) }).operation
        [void](Wait-AgentOperation $top 'waiting_for_the_person')
        $title = 'Supprimer définitivement jeter-3'
        $red = 'Supprimer définitivement'
        Set-RedUnderAnswer $title
        # what each click falls on, as the page has it
        [void](Read-Page "(() => { addEventListener('click', (e) => window.smokeClicks?.push(e.target.innerText?.trim()), true); return true; })()")
        for ($try = 0; $try -lt 5; $try++) {
            Open-Panel
            [void](Read-Page '(() => { window.smokeClicks = []; return true; })()')
            $between = Invoke-DoubleClick (Get-RowButton $title 'Répondre') '« Répondre »' (Get-WindowButton $red)
            if ($null -ne $between) { break }
            # (drawn too late for a double click: again)
            [void](Wait-Until 'the question is there' 5 { (Get-State).ops.question.kind -eq 'delete' })
            Send-Keys 'Escape'
            [void](Wait-Until 'Échap leaves the question' 5 { -not (Get-State).ops.question })
        }
        Assert-That ($null -ne $between) 'the red button was never drawn in time for the second click of a double click'
        Write-Host "between the two clicks: $between ms"
        Start-Sleep -Milliseconds 800
        Save-Shot 'agents-delete-one'
        $clicks = Read-Page "smokeClicks.join('|')"
        Assert-That ($clicks -eq "Répondre|$red") "the double click did not try the red button, but: $clicks"
        Assert-That ((Get-State).ops.question.kind -eq 'delete') 'the second click answered the question'
        Assert-That (Test-Path $third) 'the second click deleted the file'
        [void](Wait-AgentOperation $op 'waiting_for_the_person')
        Invoke-WindowButton $red
        [void](Wait-AgentOperation $op 'done')
        Assert-That (-not (Test-Path $third)) 'the click on the red button did not delete the file'
        Assert-That ((Test-Path $fourth) -and (Test-Path $fifth)) 'the other files went too'
        [void](Invoke-AgentText 'cancel' @{ operation = $above })
        [void](Invoke-AgentText 'cancel' @{ operation = $top })
        [void](Wait-Until 'the other requests are withdrawn' 5 { (Get-State).agents.asking -eq 0 })
        Assert-That ((Test-Path $fourth) -and (Test-Path $fifth)) 'the files of the requests withdrawn went'
    }
    AgentStep '« Arrêter » in the panel stops an operation under way' {
        # (zeros that no disk holds: long to pack, nothing to read)
        $big = Join-Path $A 'gros.bin'
        $stream = [System.IO.File]::Create($big)
        try { $stream.SetLength(4GB) } finally { $stream.Dispose() }
        try {
            $op = (Invoke-AgentTool 'compress' @{ sources = @($big); archive = (Join-Path $A 'gros.7z'); wait_s = 0 }).operation
            Open-Panel
            [void](Wait-Until 'its row is under way' 10 { (Get-AgentRow 'Compresser').state -eq 'running' })
            Invoke-RowButton 'Compresser' 'Arrêter'
            [void](Wait-AgentOperation $op 'stopped')
            [void](Wait-Until 'its row says « arrêté »' 10 { (Get-AgentRow 'Compresser').status -eq 'arrêté' })
            Save-Shot 'agents-stopped'
            Assert-That (-not (Test-Path (Join-Path $A 'gros.7z'))) 'half an archive stays'
        }
        finally { Remove-Item -ErrorAction Ignore $big }
        Close-Panel
    }
    AgentStep '« Montrer » opens the folder of the copies and closes the panel' {
        & $script:MakeCopies
        # (programs in the pane behind the panel: the one that the second click would start writes its marker)
        $behind = (Get-State).panes[1].tab.path
        $programs = @(1..40 | ForEach-Object { Join-Path $behind ('derriere-{0:D2}.exe' -f $_) })
        try {
            foreach ($program in $programs) { Copy-Item (Join-Path $F.Originals 'programme.exe') $program }
            [void](Wait-Until 'the pane behind lists the programs' 10 { (Get-State).panes[1].tab.rowCount -ge $programs.Count })
            # what each click falls on, as the page has it before anything stops it
            # (a button drawn as an icon, its picture under the pointer, says its accessible name)
            [void](Read-Page "(() => { addEventListener('click', (e) => { const b = e.target.closest('button'); window.smokeShown?.push((e.target.closest('.hold-row')?.innerText ?? b?.getAttribute('aria-label') ?? b?.innerText ?? '').trim()); }, true); return true; })()")
            # (the copies ended: « Montrer » is the icon « Montrer dans Hold » of the row)
            $button = Get-RowButton 'Copier 2' 'Montrer dans Hold'
            for ($try = 0; $try -lt 5; $try++) {
                Open-Panel
                [void](Read-Page '(() => { window.smokeShown = []; return true; })()')
                $between = Invoke-DoubleClick $button '« Montrer »' "({ contains: (e) => !!e?.closest('.hold-row') })"
                if ($null -ne $between) { break }
            }
            Assert-That ($null -ne $between) 'no row was behind « Montrer » in time for the second click of a double click'
            Write-Host "between the two clicks: $between ms"
            [void](Wait-Until 'the active pane is on the folder' 10 { $s = Get-State; $s.panes[$s.activePane].tab.path -eq $To })
            [void](Wait-Until 'the panel closes' 5 { -not (Test-Panel) })
            # (the time for a program to start)
            Start-Sleep -Seconds 3
            Save-Shot 'agents-shown'
            $clicks = (Read-Page "smokeShown.join('|')") -replace '\s+', ' '
            Assert-That ($clicks -match '^Montrer dans Hold\|.*derriere-') "the second click did not fall on a program, but: $clicks"
            Assert-That (-not (Test-Path $F.Marker)) 'the second click started the program behind the panel'
            $front = [Desk]::GetForegroundWindow()
            Assert-That ($front -eq $script:Window) "« $([Desk]::Title($front)) » came to the front"
            $s = Get-State
            Assert-That ($s.panes[$s.activePane].tab.path -eq $To) 'the second click left the folder'
            Assert-That ($s.panes[1].tab.path -eq $behind) 'the second click changed the pane behind'
            Assert-That (-not ($s.viewer -or $s.dialog)) 'the second click opened something in Hold'
        }
        finally {
            # (a program just started holds its file a moment)
            try { [void](Wait-Until 'the programs are taken away' 10 { Remove-Item -ErrorAction Ignore $programs; -not @($programs | Where-Object { Test-Path $_ }) }) }
            catch { Add-Warning "$_" }
            Remove-Item -ErrorAction Ignore $F.Marker
        }
    }
    AgentStep '« Annuler » in the panel takes the copies away' {
        & $script:MakeCopies
        $title = (Get-State).agents.agents[0].ops | Where-Object { $_.canUndo -and $_.title.StartsWith('Copier 2') } | Select-Object -First 1 -ExpandProperty title
        Assert-That ([bool]$title) 'no copy can be undone in the panel'
        Open-Panel
        Invoke-RowButton $title 'Annuler'
        [void](Wait-Until 'the copies are gone' 20 { -not (Test-Path (Join-Path $To 'un.txt')) -and -not (Test-Path (Join-Path $To 'deux.txt')) })
        [void](Wait-Until 'its row says « annulé »' 10 { (Get-AgentRow $title).status -eq 'annulé' })
        Save-Shot 'agents-undone'
        Assert-That ((Read-File (Join-Path $To 'pris.txt')) -eq 'ancien') 'the file that was there went too'
        Assert-That ((Read-File (Join-Path $A 'un.txt')) -eq 'un.txt') 'the original went'
    }
    AgentStep 'the agent moves by a rule: neither the hidden file nor the folder' {
        $sort = Join-Path $Work 'regle'
        $images = Join-Path $sort 'Images'
        New-Item -ItemType Directory -Force $images, (Join-Path $sort 'dossier.jpg') | Out-Null
        foreach ($name in 'a.jpg', 'B.JPG', 'c.txt', 'cachee.jpg') { [System.IO.File]::WriteAllText((Join-Path $sort $name), $name) }
        (Get-Item (Join-Path $sort 'cachee.jpg')).Attributes = 'Hidden'
        $op = Invoke-AgentTool 'move' @{ from = $sort; match = @('*.jpg'); folder = $images }
        Assert-That ($op.state -eq 'done' -and $op.made -eq 2) "the move says: $($op | ConvertTo-Json -Compress -Depth 5)"
        Assert-That ($op.match.taken -eq 2 -and $op.match.hidden_names[0] -eq 'cachee.jpg') "its rule says: $($op.match | ConvertTo-Json -Compress)"
        $left = @(Get-ChildItem -Force $sort | ForEach-Object Name | Sort-Object) -join ', '
        Assert-That ($left -eq 'c.txt, cachee.jpg, dossier.jpg, Images') "left there: $left"
        Assert-That ((Read-File (Join-Path $images 'B.JPG')) -eq 'B.JPG') 'B.JPG was not moved'
    }
    AgentStep 'the agent leaves: « déconnecté », its operations stay; Échap gives the pane back' {
        Open-Panel
        Stop-Agent
        [void](Wait-Until 'the panel says « déconnecté »' 10 { (Read-Page "[...document.querySelectorAll('.hold-agents-who [role=img]')].map((e) => e.getAttribute('aria-label')).join('\n')") -eq 'agent de fumée, déconnecté' })
        Assert-That (@((Get-State).agents.agents[0].ops).Count -ge 4) 'its operations went with it'
        Close-Panel
        Set-Cursor 'texte.txt'
    }
}

# The files window of the Hold that runs, hidden or not; nothing without a Hold.
function Get-HoldWindow {
    $hold = Get-Process hold -ErrorAction Ignore | Select-Object -First 1
    if (-not $hold) { return }
    [Desk]::Windows($hold.Id) | Where-Object { $_[4] -eq 'Hold' } | Select-Object -First 1 | ForEach-Object { $_[0] }
}

# Starts another program and puts its window in front, as the person's work: $script:OtherWindow.
function Start-Other {
    Start-Process notepad.exe
    $script:OtherWindow = Wait-Until 'another program has a window' 20 {
        Get-Process | Where-Object { $_.ProcessName -match 'notepad' -and $_.MainWindowHandle -ne 0 } | Select-Object -First 1 -ExpandProperty MainWindowHandle
    }
    [Desk]::Raise($script:OtherWindow)
    [void](Wait-Until 'the other program is in front' 5 { [Desk]::GetForegroundWindow() -eq $script:OtherWindow })
}

function Stop-Other {
    if (-not $script:OtherWindow) { return }
    # (its window's process: the one started may have handed over to another)
    $id = [uint32]0
    [void][Desk]::GetWindowThreadProcessId($script:OtherWindow, [ref]$id)
    if ($id) { Stop-Process -Id $id }
    $script:OtherWindow = $null
}

function Assert-OtherInFront([string]$When) {
    $front = [Desk]::GetForegroundWindow()
    Assert-That ($front -eq $script:OtherWindow) "$When, « $([Desk]::Title($front)) » came to the front"
}

# Hold closed, an agent calls: it starts without its window. $Beside: hold-mcp.exe beside the hold.exe installed.
# $AppData: settings the person left, whose file must come out as it was. The desktop starts Hold, with its
# own environment: they are put in the real %APPDATA%, and the variables given to the account.
function Test-Background([string]$Beside, [string]$Exe, [string]$AppData, [string]$Work) {
    $folder = Join-Path $env:APPDATA 'Hold'
    New-Item -ItemType Directory -Force $folder | Out-Null
    $settings = Join-Path $folder 'settings.json'
    Copy-Item (Join-Path $AppData 'Hold\settings.json') $settings
    $script:TraceFile = Join-Path $folder 'trace.log'
    # (the agent's own: Hold must not have it)
    $environment = @{ APPDATA = (Join-Path $Work 'appdata-agent') }
    $doomed = Join-Path $Work 'jeter-fermé.txt'
    [System.IO.File]::WriteAllText($doomed, 'x')
    # (not $before: Step has one of its own, which its body would see)
    $asLeft = Get-Content $settings -Raw
    $place = ($asLeft | ConvertFrom-Json).window
    if (-not $place) { throw "no window's place in $settings to start from" }

    Step 'Hold closed, an agent calls: it answers, no window, the keyboard stays' {
        Assert-That (-not (Get-Process hold -ErrorAction Ignore)) 'a Hold runs already'
        Start-Other
        Start-Agent $Beside 'agent de fond' $environment
        Assert-That ((Invoke-AgentTool 'status').panes.Count -ge 1) 'status gives no pane'
        Start-Sleep -Seconds 2
        $window = Get-HoldWindow
        Assert-That ([bool]$window) 'Hold has no window to show later'
        Assert-That (-not [Desk]::IsWindowVisible($window)) "Hold's window shows"
        Assert-OtherInFront 'after a start for an agent'
        Assert-That (@(Get-Process hold).Count -eq 1) 'there is not one hold.exe'
        Save-Shot 'background-start'
    }
    Step 'the agent leaves: Hold closes by itself, the settings as they were' {
        Stop-Agent
        [void](Wait-Until 'Hold closes by itself' 30 { -not (Get-Process hold -ErrorAction Ignore) })
        Assert-That ((Get-Content $settings -Raw) -eq $asLeft) 'the settings changed'
        Assert-OtherInFront 'as it closed'
    }
    Step 'its question brings Hold in the taskbar alone; opened, it is the window as it was left' {
        Start-Agent $Beside 'agent de fond' $environment
        $script:Asked = (Invoke-AgentTool 'delete_permanently' @{ paths = @($doomed) }).operation
        $script:Window = Get-HoldWindow
        [void](Wait-Until 'its button is in the taskbar' 10 { [Desk]::IsWindowVisible($script:Window) })
        Assert-That ([Desk]::IsIconic($script:Window)) 'the window opened by itself'
        Assert-OtherInFront 'after a question'
        Save-Shot 'background-question'
        # (restored, as a click on its button does)
        [void][Desk]::ShowWindow($script:Window, 9)
        [void](Wait-Until 'the window opens' 10 { -not [Desk]::IsIconic($script:Window) })
        Start-Sleep -Seconds 2
        Assert-That ([Desk]::IsWindowVisible($script:Window)) 'the window went away again'
        Assert-Front
        Save-Shot 'background-opened'
        Assert-That ((Get-ColourCount) -gt 30) 'the window is blank'
        $r = [Desk+RECT]::new()
        [void][Desk]::GetWindowRect($script:Window, [ref]$r)
        Assert-That ($r.Left -eq $place.x -and $r.Top -eq $place.y) "the window is at $($r.Left), $($r.Top), not at $($place.x), $($place.y)"
        Assert-That (Test-Path $doomed) 'the file went without an answer'
        [void](Invoke-AgentText 'cancel' @{ operation = $script:Asked })
    }
    Step 'once shown, Hold is the person''s: it does not close by itself' {
        Stop-Agent
        Start-Sleep -Seconds 9
        Assert-That ([bool](Get-Process hold -ErrorAction Ignore)) 'Hold closed by itself under the person'
        Send-Keys 'Alt+F4'
        [void](Wait-Until 'Alt F4 closes it' 15 { -not (Get-Process hold -ErrorAction Ignore) })
    }
    Step 'a person starts Hold while it runs for an agent: its window comes at once, with the keyboard' {
        [Desk]::Raise($script:OtherWindow)
        Start-Agent $Beside 'agent de fond' $environment
        [void](Invoke-AgentTool 'status')
        $script:Window = Get-HoldWindow
        Assert-That (-not [Desk]::IsWindowVisible($script:Window)) "Hold's window shows"
        $second = Start-Process $Exe -PassThru
        [void](Wait-Until 'the window shows' 10 { [Desk]::IsWindowVisible($script:Window) })
        [void](Wait-Until 'it is in front' 5 { [Desk]::GetForegroundWindow() -eq $script:Window })
        Assert-That ($second.WaitForExit(15000)) 'the second hold.exe still runs after 15 s'
        Start-Sleep -Seconds 2
        Save-Shot 'background-person'
        Assert-That ((Get-ColourCount) -gt 30) 'the window is blank'
        Send-Keys 'Alt+F4'
        [void](Wait-Until 'Alt F4 closes it' 15 { -not (Get-Process hold -ErrorAction Ignore) })
    }
    Step 'its Hold closed by the person, the same agent calls again: another starts' {
        [Desk]::Raise($script:OtherWindow)
        Assert-That ((Invoke-AgentTool 'status').panes.Count -ge 1) 'status gives no pane'
        Assert-That (-not [Desk]::IsWindowVisible((Get-HoldWindow))) "Hold's window shows"
        Assert-OtherInFront 'after a second start'
        Stop-Agent
        [void](Wait-Until 'Hold closes by itself' 30 { -not (Get-Process hold -ErrorAction Ignore) })
        Assert-NoPanic
    }
}
