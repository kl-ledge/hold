# Reads Hold's page through WebView2's debugging port: the snapshot Rust holds and what is
# really in the page. It only reads: every gesture is a key press or a click (desktop.ps1).
# Dot-sourced by smoke.ps1.

$script:Socket = $null
$script:CallId = 0

function Connect-Page([int]$Port) {
    $target = Wait-Until 'the page answers on the debugging port' 30 {
        # (in parentheses: Invoke-RestMethod gives a JSON list as one object)
        # (Hold's own page: a page still blank, before Hold's address, has no Tauri yet)
        try { (Invoke-RestMethod "http://127.0.0.1:$Port/json/list" -TimeoutSec 2) | Where-Object { $_.type -eq 'page' -and $_.url -like 'http://tauri.localhost/*' } | Select-Object -First 1 }
        catch { $null }
    }
    $script:Socket = [System.Net.WebSockets.ClientWebSocket]::new()
    [void]$script:Socket.ConnectAsync($target.webSocketDebuggerUrl, [System.Threading.CancellationToken]::None).GetAwaiter().GetResult()
    [void](Invoke-Page 'Runtime.enable' @{})
    [void](Invoke-Page 'Log.enable' @{})
    # the page answers on the port before Tauri is in it: what reads the snapshot waits for that, never longer than 30 s
    [void](Wait-Until "Tauri is in the page ($($target.url))" 30 {
            try { Read-Page "typeof window.__TAURI_INTERNALS__?.invoke === 'function'" } catch { $false }
        })
}

function Disconnect-Page {
    if ($script:Socket) { $script:Socket.Dispose() }
    $script:Socket = $null
}

# One call; what the page says meanwhile (errors, refused loads) goes to page.log.
function Invoke-Page([string]$Method, $Params) {
    $id = ++$script:CallId
    $limit = [System.Threading.CancellationTokenSource]::new(15000)
    try {
        $json = @{ id = $id; method = $Method; params = $Params } | ConvertTo-Json -Depth 5 -Compress
        $sent = [System.ArraySegment[byte]]::new([System.Text.Encoding]::UTF8.GetBytes($json))
        [void]$script:Socket.SendAsync($sent, 'Text', $true, $limit.Token).GetAwaiter().GetResult()
        $buffer = [byte[]]::new(65536)
        while ($true) {
            $whole = [System.IO.MemoryStream]::new()
            do {
                $got = $script:Socket.ReceiveAsync([System.ArraySegment[byte]]::new($buffer), $limit.Token).GetAwaiter().GetResult()
                if ($got.MessageType -eq 'Close') { throw 'the page closed its debugging port' }
                $whole.Write($buffer, 0, $got.Count)
            } until ($got.EndOfMessage)
            $text = [System.Text.Encoding]::UTF8.GetString($whole.ToArray())
            $message = $text | ConvertFrom-Json -Depth 50
            if ($message.PSObject.Properties['id'] -and $message.id -eq $id) {
                if ($message.PSObject.Properties['error']) { throw "$Method : $($message.error.message)" }
                return $message.result
            }
            if ($message.PSObject.Properties['method'] -and $message.method -in 'Runtime.exceptionThrown', 'Log.entryAdded', 'Runtime.consoleAPICalled') {
                $text | Add-Content (Join-Path $Out 'page.log')
            }
        }
    }
    finally { $limit.Dispose() }
}

# The value of a JavaScript expression, through JSON.
function Read-Page([string]$Expression) {
    $params = @{ expression = "(async () => JSON.stringify(await ($Expression)))()"; awaitPromise = $true; returnByValue = $true }
    $answer = Invoke-Page 'Runtime.evaluate' $params
    if ($answer.PSObject.Properties['exceptionDetails']) { throw "in the page: $($answer.exceptionDetails.exception.description)" }
    if ($answer.result.PSObject.Properties['value']) { $answer.result.value | ConvertFrom-Json -Depth 50 }
}

# The snapshot, as the views get it.
function Get-State {
    Read-Page "window.__TAURI_INTERNALS__.invoke('get_snapshot').then((s) => ({ ...s, keymap: [] }))"
}

function Get-Tab { $s = Get-State; $s.panes[$s.activePane].tab }

function Get-Text([string]$Selector) {
    Read-Page "[...document.querySelectorAll('$Selector')].map((e) => e.innerText).join('\n')"
}

# The text of the element that has the keyboard.
function Get-Focused { Read-Page '(document.activeElement?.innerText ?? "").trim()' }

# Clicks the button $Label of the copies window's card $Title, where the page has it.
function Invoke-CardButton([string]$Title, [string]$Label) {
    $r = Read-Page @"
(() => {
    const card = [...document.querySelectorAll('.hold-copy-card')].find((c) => c.querySelector('.hold-copy-title').textContent === $(ConvertTo-Json $Title));
    const button = [...(card?.querySelectorAll('button') ?? [])].find((b) => b.textContent === $(ConvertTo-Json $Label));
    if (!button) return null;
    const r = button.getBoundingClientRect();
    return { x: r.x + r.width / 2, y: r.y + r.height / 2, s: devicePixelRatio };
})()
"@
    if (-not $r) { throw "no button « $Label » on a card « $Title »" }
    Assert-Front
    $o = [Desk]::Client($script:Window)
    [Desk]::Click([int]($o.X + $r.x * $r.s), [int]($o.Y + $r.y * $r.s))
}

# Clicks the button $Label inside $Selector, where the page has it.
function Invoke-Button([string]$Selector, [string]$Label) {
    $r = Read-Page @"
(() => {
    const button = [...document.querySelectorAll('$Selector button')].find((b) => b.textContent === $(ConvertTo-Json $Label));
    if (!button) return null;
    const r = button.getBoundingClientRect();
    return { x: r.x + r.width / 2, y: r.y + r.height / 2, s: devicePixelRatio };
})()
"@
    if (-not $r) { throw "no button « $Label » in « $Selector »" }
    Assert-Front
    $o = [Desk]::Client($script:Window)
    [Desk]::Click([int]($o.X + $r.x * $r.s), [int]($o.Y + $r.y * $r.s))
}

# The colour the last picture has inside the element, at a share of its width and height.
function Get-Colour([string]$Selector, [double]$Across, [double]$Down) {
    $r = Read-Page "(() => { const e = document.querySelector('$Selector'); if (!e) return null; const r = e.getBoundingClientRect(); return { x: r.x, y: r.y, w: r.width, h: r.height, s: devicePixelRatio }; })()"
    if (-not $r) { throw "nothing in the page is « $Selector »" }
    $o = [Desk]::Client($script:Window)
    $p = $script:LastShot.GetPixel([int]($o.X + ($r.x + $r.w * $Across) * $r.s), [int]($o.Y + ($r.y + $r.h * $Down) * $r.s))
    @($p.R, $p.G, $p.B)
}

function Assert-Colour([string]$Selector, [double]$Across, [double]$Down, $Wanted, [string]$What) {
    $got = Get-Colour $Selector $Across $Down
    $far = (0..2 | ForEach-Object { [math]::Abs($got[$_] - $Wanted[$_]) } | Measure-Object -Maximum).Maximum
    if ($far -gt 24) { throw "$What is not drawn on the screen: rgb($($got -join ', ')) where rgb($($Wanted -join ', ')) was expected" }
}
