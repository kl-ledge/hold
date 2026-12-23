# Reads Hold's page through WebView2's debugging port: the snapshot Rust holds and what is
# really in the page. It only reads: every gesture is a key press (desktop.ps1). Dot-sourced
# by smoke.ps1.

$script:Socket = $null
$script:CallId = 0

function Connect-Page([int]$Port) {
    $target = Wait-Until 'the page answers on the debugging port' 30 {
        # (in parentheses: Invoke-RestMethod gives a JSON list as one object)
        try { (Invoke-RestMethod "http://127.0.0.1:$Port/json/list" -TimeoutSec 2) | Where-Object type -EQ 'page' | Select-Object -First 1 }
        catch { $null }
    }
    $script:Socket = [System.Net.WebSockets.ClientWebSocket]::new()
    [void]$script:Socket.ConnectAsync($target.webSocketDebuggerUrl, [System.Threading.CancellationToken]::None).GetAwaiter().GetResult()
    [void](Invoke-Page 'Runtime.enable' @{})
    [void](Invoke-Page 'Log.enable' @{})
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
