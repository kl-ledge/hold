# An agent on the Hold that runs: a small MCP client over the stdin and stdout of hold-mcp.exe,
# the way Claude Code launches it. Dot-sourced by smoke.ps1.

$script:Agent = $null
$script:OtherWindow = $null
$script:AgentCall = 0

# $Environment: variables that the Hold it starts gets too.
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
    $script:Agent.StandardInput.WriteLine((@{ jsonrpc = '2.0'; id = $id; method = $Method; params = $Params } | ConvertTo-Json -Depth 8 -Compress))
    $script:Agent.StandardInput.Flush()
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

# What a tool answers, read from its JSON; its refusal stops the check.
function Invoke-AgentTool([string]$Name, $Arguments = @{}) {
    $result = Invoke-Agent 'tools/call' @{ name = $Name; arguments = $Arguments }
    $text = $result.content[0].text
    if ($result.PSObject.Properties['isError'] -and $result.isError) { throw "the tool $Name says: $text" }
    $text | ConvertFrom-Json -Depth 50
}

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

# Clicks the button that the page's $Find gives, where the page has it. $Twice: a double click.
function Invoke-Found([string]$Find, [string]$What, [switch]$Twice) {
    $r = Read-Page @"
(() => {
    const button = $Find;
    if (!button) return null;
    button.scrollIntoView({ block: 'nearest' });
    const r = button.getBoundingClientRect();
    return { x: r.x + r.width / 2, y: r.y + r.height / 2, s: devicePixelRatio };
})()
"@
    if (-not $r) { throw "no button $What" }
    Assert-Front
    $o = [Desk]::Client($script:Window)
    $times = if ($Twice) { 2 } else { 1 }
    [Desk]::Click([int]($o.X + $r.x * $r.s), [int]($o.Y + $r.y * $r.s), $times)
}

# Clicks the button $Label of the panel's row that begins with $Title.
function Invoke-RowButton([string]$Title, [string]$Label, [switch]$Twice) {
    Invoke-Found (Get-RowButton $Title $Label) "« $Label » on a row « $Title »" -Twice:$Twice
}

# What finds it in the page.
function Get-RowButton([string]$Title, [string]$Label) {
    @"
(() => {
    const row = [...document.querySelectorAll('.hold-agents [data-op]')].find((c) => c.querySelector('.hold-copy-title').textContent.startsWith($(ConvertTo-Json $Title)));
    return [...(row?.querySelectorAll('button') ?? [])].find((b) => b.textContent === $(ConvertTo-Json $Label));
})()
"@
}

# Clicks the button $Label of the window that asks.
function Invoke-WindowButton([string]$Label) { Invoke-Found (Get-WindowButton $Label) "« $Label » in the window" }

# What finds it in the page.
function Get-WindowButton([string]$Label) {
    "[...document.querySelectorAll('[aria-modal=true] button')].find((b) => b.innerText.trim() === $(ConvertTo-Json $Label))"
}

# The middle of the button that the page's $Find gives, and its edges, in the page's pixels; `h` is the page's height.
function Get-Button([string]$Find, [string]$What) {
    $r = Read-Page @"
(() => {
    const r = $($Find)?.getBoundingClientRect();
    return r ? { x: r.x + r.width / 2, y: r.y + r.height / 2, left: r.left, right: r.right, top: r.top, bottom: r.bottom, h: innerHeight, s: devicePixelRatio } : null;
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
        $row = Get-Button $answer '« Répondre »'
        Invoke-RowButton $Title 'Répondre'
        [void](Wait-Until 'the question opens' 5 { (Get-State).ops.question.kind -eq 'delete' })
        [void](Wait-Until 'its red button is drawn' 5 { Read-Page "!!$red" })
        $button = Get-Button $red 'red'
        Send-Keys 'Escape'
        [void](Wait-Until 'Échap leaves the question' 5 { -not (Get-State).ops.question })
        # (some pixels inside, for a click rounded to the pixel)
        if ($row.x -gt $button.left + 4 -and $row.x -lt $button.right - 4 -and $row.y -gt $button.top + 4 -and $row.y -lt $button.bottom - 4) { return }
        # the row keeps its place from the top, the question is in the middle: it moves by half
        $by = [int](2 * ($row.y - $button.y) * $row.s)
        $r = [Desk+RECT]::new()
        [void][Desk]::GetWindowRect($script:Window, [ref]$r)
        [Desk]::Place($script:Window, $r.Left, $r.Top, $r.Right - $r.Left, $r.Bottom - $r.Top + $by)
        [void](Wait-Until 'the page has another height' 5 { (Read-Page 'innerHeight') -ne $row.h })
        Start-Sleep -Milliseconds 300
    }
    throw "the red button cannot be put under « Répondre »: $($row | ConvertTo-Json -Compress) and $($button | ConvertTo-Json -Compress)"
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
    $third = Join-Path $A 'jeter-3.txt'
    $doomed = @('jeter-1.txt', 'jeter-2.txt' | ForEach-Object { Join-Path $A $_ })

    Step 'no agent: no indicator' {
        Reset-Panes
        Assert-That (-not (Read-Page "!!document.querySelector('.hold-agents-chip')")) 'the indicator shows before any agent came'
    }
    Step 'an agent connects: the indicator, nothing else moves' {
        $before = Get-Place
        Start-Agent $Program 'agent de fumée'
        Assert-That ((Invoke-AgentTool 'status').panes.Count -eq 2) 'status does not give the two panes'
        [void](Wait-Until 'the indicator is there' 5 { (Get-Text '.hold-agents-words') -eq 'Agents' })
        Save-Shot 'agents-indicator'
        Assert-That ((Get-State).agents.agents[0].name -eq 'agent de fumée') 'the panel does not have its name'
        Assert-That ((Get-Place) -eq $before) "the agent moved something: $before, then $(Get-Place)"
    }
    Step 'the agent copies in the background' {
        $before = Get-Place
        $op = Invoke-AgentTool 'copy' @{ sources = @((Join-Path $A 'un.txt'), (Join-Path $A 'deux.txt')); folder = $To }
        [void](Wait-AgentOperation $op.operation 'done')
        Assert-That ((Read-File (Join-Path $To 'un.txt')) -eq 'un.txt') 'un.txt was not copied'
        Assert-That ((Read-File (Join-Path $To 'deux.txt')) -eq 'deux.txt') 'deux.txt was not copied'
        Assert-That ((Get-Place) -eq $before) "the copy moved something: $before, then $(Get-Place)"
    }
    Step 'Ctrl Maj J opens the panel and closes it, no developer tools' {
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
    Step 'a taken name waits for the person: nothing opens, nothing is replaced' {
        $before = Get-Place
        $script:Clashing = (Invoke-AgentTool 'copy' @{ sources = @(Join-Path $A 'pris.txt'); folder = $To }).operation
        [void](Wait-AgentOperation $script:Clashing 'waiting_for_the_person')
        [void](Wait-Until 'the indicator says it' 5 { (Get-Text '.hold-agents-words') -eq '1 question' })
        Save-Shot 'agents-question-waits'
        Assert-That (-not (Get-State).ops.question) 'the question opened by itself'
        Assert-That ((Get-Place) -eq $before) "the question moved something: $before, then $(Get-Place)"
        Assert-That ((Read-File (Join-Path $To 'pris.txt')) -eq 'ancien') 'the file was replaced without an answer'
    }
    Step 'its question opened from the panel, left with Échap: it still waits' {
        Open-Question 'conflict'
        Save-Shot 'agents-conflict'
        Send-Keys 'Escape'
        [void](Wait-Until 'Échap leaves the question' 5 { -not (Get-State).ops.question })
        [void](Wait-AgentOperation $script:Clashing 'waiting_for_the_person')
        Assert-That ((Get-State).agents.asking -eq 1) 'the indicator lost the question'
    }
    Step 'its question answered « Ignorer »: the file there stays' {
        Open-Question 'conflict'
        [void](Wait-Until '« Ignorer » has the keyboard' 5 { (Get-Focused) -eq 'Ignorer' })
        Send-Keys 'Enter'
        [void](Wait-AgentOperation $script:Clashing 'done_with_items_left_out')
        Assert-That ((Read-File (Join-Path $To 'pris.txt')) -eq 'ancien') 'the file was replaced'
        Close-Panel
    }
    Step 'a permanent deletion asked, Entrée: refused, the files stay' {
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
    Step 'asked again, Tab to the red button: these two files go, nothing else' {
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
    Step 'a double click on « Répondre » deletes nothing; a click on the red button after its delay does' {
        $op = (Invoke-AgentTool 'delete_permanently' @{ paths = @($third) }).operation
        [void](Wait-AgentOperation $op 'waiting_for_the_person')
        # (a second request above its row: the first row is too high for the red button in the smallest window)
        $fourth = Join-Path $A 'jeter-4.txt'
        [System.IO.File]::WriteAllText($fourth, 'jeter-4.txt')
        $above = (Invoke-AgentTool 'delete_permanently' @{ paths = @($fourth) }).operation
        [void](Wait-AgentOperation $above 'waiting_for_the_person')
        $title = 'Supprimer définitivement jeter-3'
        $place = [Desk+RECT]::new()
        [void][Desk]::GetWindowRect($script:Window, [ref]$place)
        Set-RedUnderAnswer $title
        # what each click falls on, as the page has it
        [void](Read-Page "(() => { window.smokeClicks = []; addEventListener('click', (e) => smokeClicks.push(e.target.innerText?.trim()), true); return true; })()")
        Open-Panel
        Invoke-RowButton $title 'Répondre' -Twice
        [void](Wait-Until 'the question is there' 5 { (Get-State).ops.question.kind -eq 'delete' })
        Start-Sleep -Milliseconds 800
        Save-Shot 'agents-delete-one'
        $clicks = Read-Page "smokeClicks.join('|')"
        Assert-That ($clicks -eq 'Répondre|Supprimer définitivement') "the double click did not try the red button, but: $clicks"
        Assert-That ((Get-State).ops.question.kind -eq 'delete') 'the second click answered the question'
        Assert-That (Test-Path $third) 'the second click deleted the file'
        [void](Wait-AgentOperation $op 'waiting_for_the_person')
        Invoke-WindowButton 'Supprimer définitivement'
        [void](Wait-AgentOperation $op 'done')
        Assert-That (-not (Test-Path $third)) 'the click on the red button did not delete the file'
        Assert-That (Test-Path $fourth) 'the other file went too'
        [void](Invoke-AgentTool 'cancel' @{ operation = $above })
        [void](Wait-Until 'the other request is withdrawn' 5 { (Get-State).agents.asking -eq 0 })
        [Desk]::Place($script:Window, $place.Left, $place.Top, $place.Right - $place.Left, $place.Bottom - $place.Top)
        Close-Panel
    }
    Step '« Arrêter » in the panel stops an operation under way' {
        # (zeros that no disk holds: long to pack, nothing to read)
        $big = Join-Path $A 'gros.bin'
        $stream = [System.IO.File]::Create($big)
        try { $stream.SetLength(4GB) } finally { $stream.Dispose() }
        try {
            $op = (Invoke-AgentTool 'compress' @{ sources = @($big); archive = (Join-Path $A 'gros.7z') }).operation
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
    Step '« Montrer » opens the folder of the copies and closes the panel' {
        Open-Panel
        Invoke-RowButton 'Copier 2' 'Montrer'
        [void](Wait-Until 'the active pane is on the folder' 10 { $s = Get-State; $s.panes[$s.activePane].tab.path -eq $To })
        [void](Wait-Until 'the panel closes' 5 { -not (Test-Panel) })
        Save-Shot 'agents-shown'
        # (it came in a tab of its own)
        Send-Keys 'Ctrl+W'
        Reset-Panes
    }
    Step '« Annuler » in the panel takes the copies away' {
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
    Step 'the agent leaves: « déconnecté », its operations stay; Échap gives the pane back' {
        Stop-Agent
        [void](Wait-Until 'the panel says « déconnecté »' 10 { (Get-Text '.hold-agents-who') -match 'déconnecté' })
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
# $AppData: settings the person left, whose file must come out as it was.
function Test-Background([string]$Beside, [string]$Exe, [string]$AppData, [string]$Work) {
    $settings = Join-Path $AppData 'Hold\settings.json'
    $script:TraceFile = Join-Path $AppData 'Hold\trace.log'
    # (it closes 5 s after the last agent, not 5 minutes)
    $environment = @{ APPDATA = $AppData; HOLD_TRACE = '1'; HOLD_IDLE_EXIT = '5' }
    $doomed = Join-Path $Work 'jeter-fermé.txt'
    [System.IO.File]::WriteAllText($doomed, 'x')
    $before = Get-Content $settings -Raw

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
        Assert-That ((Get-Content $settings -Raw) -eq $before) 'the settings changed'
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
        $place = ($before | ConvertFrom-Json).window
        $r = [Desk+RECT]::new()
        [void][Desk]::GetWindowRect($script:Window, [ref]$r)
        Assert-That ($r.Left -eq $place.x -and $r.Top -eq $place.y) "the window is at $($r.Left), $($r.Top), not at $($place.x), $($place.y)"
        Assert-That (Test-Path $doomed) 'the file went without an answer'
        [void](Invoke-AgentTool 'cancel' @{ operation = $script:Asked })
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
        $second = Start-Process $Exe -PassThru -Environment @{ APPDATA = $AppData }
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
