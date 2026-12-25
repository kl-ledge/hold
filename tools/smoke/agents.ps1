# An agent on the Hold that runs: a small MCP client over the stdin and stdout of hold-mcp.exe,
# the way Claude Code launches it. Dot-sourced by smoke.ps1.

$script:Agent = $null
$script:AgentCall = 0

function Start-Agent([string]$Program, [string]$Name) {
    $utf8 = [System.Text.UTF8Encoding]::new($false)
    $start = [System.Diagnostics.ProcessStartInfo]::new($Program)
    $start.UseShellExecute = $false
    $start.CreateNoWindow = $true
    $start.RedirectStandardInput = $true
    $start.RedirectStandardOutput = $true
    $start.StandardInputEncoding = $utf8
    $start.StandardOutputEncoding = $utf8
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

# Clicks the button $Label of the panel's row that begins with $Title, where the page has it.
function Invoke-RowButton([string]$Title, [string]$Label) {
    $r = Read-Page @"
(() => {
    const row = [...document.querySelectorAll('.hold-agents [data-op]')].find((c) => c.querySelector('.hold-copy-title').textContent.startsWith($(ConvertTo-Json $Title)));
    const button = [...(row?.querySelectorAll('button') ?? [])].find((b) => b.textContent === $(ConvertTo-Json $Label));
    if (!button) return null;
    button.scrollIntoView({ block: 'nearest' });
    const r = button.getBoundingClientRect();
    return { x: r.x + r.width / 2, y: r.y + r.height / 2, s: devicePixelRatio };
})()
"@
    if (-not $r) { throw "no button « $Label » on a row « $Title »" }
    Assert-Front
    $o = [Desk]::Client($script:Window)
    [Desk]::Click([int]($o.X + $r.x * $r.s), [int]($o.Y + $r.y * $r.s))
}

# The whole pass: $Work gets a folder of its own, neither pane shows it.
function Test-Agents([string]$Program, [string]$Work) {
    $A = Join-Path $Work 'agent'
    $To = Join-Path $A 'copies'
    New-Item -ItemType Directory -Force $A, $To | Out-Null
    foreach ($name in 'un.txt', 'deux.txt', 'pris.txt', 'jeter-1.txt', 'jeter-2.txt') {
        [System.IO.File]::WriteAllText((Join-Path $A $name), $name)
    }
    [System.IO.File]::WriteAllText((Join-Path $To 'pris.txt'), 'ancien')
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
        Send-Keys 'Enter'
        [void](Wait-AgentOperation $op 'done')
        $left = @(Get-ChildItem -File $A | ForEach-Object Name | Sort-Object)
        Assert-That (($left -join '|') -eq 'deux.txt|pris.txt|un.txt') "left in the folder: $($left -join ', ')"
        Close-Panel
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
