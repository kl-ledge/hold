# « Quoi de neuf » on the installed Hold, started on settings from before `lastSeenVersion`: the page opens with the
# newest notes and the clip plays in WebView2, under the CSP of the installed application; a click on its bar goes there;
# Escape closes it, and it does not come back. Dot-sourced by smoke.ps1.
#
# The other checks have `lastSeenVersion` 999.0.0 in their settings: the page would take their keys.

# The newest notes the Hold installed can show, those of its version or below; nothing when there are none.
function Get-NewsVersion([string]$Folder, [string]$Installed) {
    $limit = [semver]$Installed
    Get-ChildItem -Directory $Folder | Where-Object { Test-Path (Join-Path $_.FullName 'notes.json') } |
        ForEach-Object { [semver]$_.Name } | Where-Object { $_ -le $limit } |
        Sort-Object -Descending | Select-Object -First 1
}

# The version whose news were seen, as the settings file has it; $null without one.
function Get-LastSeen([string]$File) { try { (Read-File $File | ConvertFrom-Json).lastSeenVersion } catch { $null } }

function Test-NewsPage { Read-Page "!!document.querySelector('.hold-news')" }

# The clip in front: where it is, twice, 300 ms apart (of the same video: the next clip starts from 0 again). `broken`:
# the page has its message in the place of the video.
function Get-NewsVideo {
    Read-Page @"
(async () => {
    const v = document.querySelector('.hold-news video');
    if (!v) return { video: false, broken: !!document.querySelector('.hold-news-broken') };
    const from = v.currentTime;
    await new Promise((go) => setTimeout(go, 300));
    const error = v.error && { code: v.error.code, message: v.error.message };
    return { video: true, broken: false, from, to: v.currentTime, paused: v.paused, ready: v.readyState, network: v.networkState, error };
})()
"@
}

# Why the clip does not play, for the failure's message. The page takes a video that fails away, and its error with it:
# the page is loaded again, with a listener that keeps the error (Hold still has the news open, and shows them again).
function Get-NewsWhy {
    try {
        $v = Get-NewsVideo
        if ($v.video) {
            $played = Read-Page "(async () => { const v = document.querySelector('.hold-news video'); if (!v) return 'the video went away'; const late = new Promise((go) => setTimeout(go, 5000, 'play() did not answer in 5 s')); return Promise.race([late, v.play().then(() => 'play() resolved', (e) => 'play() refused: ' + e.name + ': ' + e.message)]); })()"
            $sound = @(Get-CimInstance Win32_SoundDevice -ErrorAction Ignore).Count
            return "paused $($v.paused), at $($v.to), ready $($v.ready), network $($v.network), video.error $($v.error.code) « $($v.error.message) »; $played; $sound sound device(s)"
        }
        if (-not $v.broken) { return 'no video in the page' }
        [void](Invoke-Page 'Page.enable' @{})
        [void](Invoke-Page 'Page.addScriptToEvaluateOnNewDocument' @{
                source = "document.addEventListener('error', (e) => { const x = e.target.error; if (x) window.holdNewsError = { code: x.code, message: x.message }; }, true)"
            })
        [void](Invoke-Page 'Page.reload' @{})
        # (while it loads, the page may not answer)
        $said = Wait-Until 'the page, loaded again, has the error of its video' 20 { try { Read-Page 'window.holdNewsError ?? null' } catch { $null } }
        "video.error $($said.code) « $($said.message) »"
    }
    catch { "why is not known: $_" }
}

# Clicks the clip's bar at $Share of its width, as a person does, and checks that the clip lands there. Without ranges in
# the application's answer (clips.rs), WebView2 can only go back to the start.
function Invoke-NewsBar([double]$Share) {
    # (where it lands is read as it does: the clip plays on)
    [void](Read-Page "(() => { window.holdNewsSeek = null; document.addEventListener('seeked', ({ target: v }) => { window.holdNewsSeek = { at: v.currentTime, length: v.duration }; }, { capture: true, once: true }); return true; })()")
    $at = Get-ScreenPoint '.hold-news-track' '' $Share
    Assert-HoldAt $at
    [Desk]::Click($at.X, $at.Y)
    $landed = Wait-Until 'the clip moves after a click on its bar' 10 { Read-Page 'window.holdNewsSeek' }
    $wanted = $Share * $landed.length
    Assert-That ([math]::Abs($landed.at - $wanted) -le 0.05 * $landed.length) "a click at $Share of the bar put the clip at $($landed.at) s of $($landed.length), not near $wanted$(if ($landed.at -lt 1) { ': it started again, its file is not served by ranges' })"
}

function Close-NewsHold {
    Disconnect-Page
    Assert-That ($script:Hold.CloseMainWindow()) 'the window does not take the close message'
    Assert-Closed
    Assert-NoPanic
}

# Starts Hold: no page, and the panes have the keyboard.
function Assert-NoNews([string]$Name, [string]$NewsData) {
    Start-DrivenHold $Name $NewsData
    [void](Wait-Until 'the pane is listed' 15 { (Get-Tab).listing -eq 'ready' })
    Assert-That ($null -eq (Get-State).whatsNew.open) 'Hold has news to show'
    Assert-That (-not (Test-NewsPage)) 'the page « Quoi de neuf » is open'
    Send-Keys 'Home'
    [void](Wait-Until 'the cursor is on the first row' 5 { (Get-Tab).cursor -eq 0 })
    Send-Keys 'Down'
    [void](Wait-Until 'the cursor goes down: the pane has the keyboard' 5 { (Get-Tab).cursor -eq 1 })
    Assert-That (-not (Test-NewsPage)) 'the page « Quoi de neuf » opened late'
    Save-Shot $Name
}

# $FirstSettings: settings without `lastSeenVersion`, as an older Hold left them.
function Test-News([string]$Exe, [string]$Repo, [string]$Work, $FirstSettings) {
    $newsData = Join-Path $Work 'appdata-news'
    $newsFile = Join-Path $newsData 'Hold\settings.json'

    Step 'the news open once and their clip plays' {
        New-Item -ItemType Directory -Force (Split-Path $newsFile) | Out-Null
        ConvertTo-Json -Depth 8 $FirstSettings | Set-Content -Encoding utf8NoBOM $newsFile
        $installed = (Get-Item $Exe).VersionInfo.ProductVersion
        $wanted = Get-NewsVersion (Join-Path $Repo 'apps\hold\whats-new') $installed
        if (-not $wanted) {
            Add-Warning "no notes yet for Hold $installed or below: only that no page opens is checked, no clip was played"
            Assert-NoNews 'news-none' $newsData
            Close-NewsHold
            return
        }
        Write-Host "Hold $installed shows the notes of $wanted"

        Start-DrivenHold 'news' $newsData
        [void](Wait-Until 'the page « Quoi de neuf » opens' 15 { Test-NewsPage })
        Assert-Front
        [void](Wait-Until 'the page has the keyboard' 5 { Read-Page "document.hasFocus() && !!document.activeElement?.closest('.hold-news')" })
        if (Read-Page "matchMedia('(prefers-reduced-motion: reduce)').matches") {
            Write-Host "Windows' animations are off: the clip waits for Espace"
            Send-Keys 'Space'
        }
        try {
            [void](Wait-Until 'the time of the clip goes on' 20 {
                    $v = Get-NewsVideo
                    if ($v.broken -or $v.error) { throw 'the clip cannot be read' }
                    $v.video -and $v.to -gt $v.from
                })
        }
        catch {
            $stuck = $_
            # (before Get-NewsWhy, which plays the clip or loads the page again)
            try { Save-Shot 'news-stuck' } catch { Write-Host "no picture: $_" }
            throw "$stuck ($(Get-NewsWhy))"
        }
        Save-Shot 'news-playing'
        Invoke-NewsBar 0.7
        Save-Shot 'news-seek'
        $shown = @((Get-State).whatsNew.open.notes.version)
        Assert-That ("$shown" -eq "$wanted") "the notes shown are those of « $shown », not of $wanted alone"
        # (read first: Get-LastSeen says $null too of a file it cannot read, as one Hold is replacing)
        $settings = Wait-Until 'the settings file reads and parses' 5 { try { Read-File $newsFile | ConvertFrom-Json } catch { $null } }
        Assert-That ($null -eq $settings.lastSeenVersion) 'the news are kept as seen before the page is closed'

        Send-Keys 'Escape'
        [void](Wait-Until 'Escape closes the page' 5 { -not (Test-NewsPage) -and $null -eq (Get-State).whatsNew.open })
        # (while Hold runs: the settings are written a moment later)
        [void](Wait-Until "the settings keep $installed as seen" 10 { (Get-LastSeen $newsFile) -eq $installed })
        Close-NewsHold

        Assert-NoNews 'news-again' $newsData
        Close-NewsHold
    }
    Disconnect-Page
    Stop-Leftover
    Save-Trace 'news'
}
