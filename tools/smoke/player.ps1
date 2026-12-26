# The player of the quick view (lot 8, PR 17) in a folder of its own: a WebM opens paused on its first image with its
# length, Tab then Espace plays it and the time goes on; an MP4 is played where WebView2 reads H.264, the card
# otherwise; an AVI shows the card « Cet aperçu ne lit pas ce format. ». Dot-sourced by smoke.ps1.
#
# The three videos of media/ last 3 s, 64×64, without sound. They were made with ffmpeg:
#   ffmpeg -f lavfi -i "testsrc=size=64x64:rate=10:duration=3" -c:v libvpx-vp9 -b:v 50k -pix_fmt yuv420p clip.webm
#   ffmpeg -f lavfi -i "testsrc=size=64x64:rate=10:duration=3" -c:v libx264 -preset veryslow -crf 40 -pix_fmt yuv420p -movflags +faststart clip.mp4
#   ffmpeg -f lavfi -i "testsrc=size=64x64:rate=10:duration=3" -c:v mpeg4 -q:v 20 clip.avi
# The MP4 is not a failure when it is not read: a Windows Server without Media Foundation has no H.264.

# (the typographic apostrophe by its code, U+2019: PowerShell reads it as a quote and would end the string on it)
$PlayerNotRead = "Cet aperçu ne lit pas ce format. Entrée l$([char]0x2019)ouvre avec le programme de Windows."
$PlayerVideo = '.hold-preview .l8-screen video'

# The quick view's video: paused or not, where it is, how long it lasts; $null while there is none.
function Get-PlayerVideo {
    Read-Page "(() => { const v = document.querySelector('$PlayerVideo'); return v && { paused: v.paused, at: v.currentTime, length: v.duration, ready: v.readyState, network: v.networkState, error: v.error && v.error.code, muted: v.muted }; })()"
}

# What the video says when it does not play, for the failure's message: its state, what play() answers when the page
# calls it (the refusal of the promise, autoplay or a missing audio device), and the sound devices of the machine.
function Get-PlayerWhy {
    $v = Get-PlayerVideo
    if ($null -eq $v) { return 'no video in the quick view' }
    $played = Read-Page "(async () => { const v = document.querySelector('$PlayerVideo'); if (!v) return 'no video'; try { await v.play(); return 'play() resolved, paused ' + v.paused; } catch (e) { return 'play() refused: ' + e.name + ': ' + e.message; } })()"
    $sound = @(Get-CimInstance Win32_SoundDevice -ErrorAction Ignore).Count
    "paused $($v.paused), at $($v.at), ready $($v.ready), network $($v.network), error $($v.error), muted $($v.muted); $played; $sound sound device(s)"
}

# The keyboard back to the list when a failed check left it in the quick view: the next checks move the cursor.
function Reset-PlayerKeys {
    if (Read-Page "!!document.activeElement?.closest('.hold-preview')") {
        Send-Keys 'Escape'
        [void](Wait-Until 'Escape gives the keyboard back to the list' 5 { -not (Read-Page "!!document.activeElement?.closest('.hold-preview')") })
    }
}

function Test-Player([string]$Work) {
    $D = Join-Path $Work 'hold-lecteur'
    New-Item -ItemType Directory -Force $D | Out-Null
    foreach ($n in 'clip.webm', 'clip.mp4', 'clip.avi') { Copy-Item (Join-Path $PSScriptRoot "media\$n") (Join-Path $D $n) }
    $script:PlayerOpened = $false

    Step 'Ctrl Q on a WebM: paused on its first image, with its length; Tab then Espace plays it, the time goes on' {
        Reset-Panes
        Invoke-SecondLaunch "`"$D`""
        Wait-Listed $D
        $script:PlayerOpened = $true
        Set-Cursor 'clip.webm'
        Send-Keys 'Ctrl+Q'
        [void](Wait-Until 'the video has its length' 15 { (Get-Text '.hold-preview .l8-time') -match '^0:00 / 0:0[23]$' })
        $v = Get-PlayerVideo
        Assert-That ($v.paused -eq $true) 'the video plays by itself'
        Assert-That ([bool](Read-Page "!!document.querySelector('.hold-preview .l8-frame-play')")) 'the paused video has no play sign'
        Save-Shot 'player-webm-paused'
        Send-Keys 'Tab'
        [void](Wait-Until 'the quick view has the keyboard' 5 { Read-Page "!!document.activeElement?.closest('.hold-preview')" })
        Send-Keys 'Space'
        try { [void](Wait-Until 'Espace plays the video' 5 { (Get-PlayerVideo).paused -eq $false }) }
        catch { throw "$_ ($(Get-PlayerWhy))" }
        try { [void](Wait-Until 'the time goes on' 10 { (Get-PlayerVideo).at -ge 1 }) }
        catch { throw "$_ ($(Get-PlayerWhy))" }
        # (the time shown follows the video's timeupdate, which WebView2 fires every 250 ms at most: it is waited for,
        # not read at once, or it can still say 0:00 while currentTime has just gone past 1 s, run 51925074561)
        try { [void](Wait-Until 'the time shown goes on' 5 { $t = Get-Text '.hold-preview .l8-time'; if ($t -match '^0:0[1-3] / 0:0[23]$') { $t } }) }
        catch { throw "the time says « $(Get-Text '.hold-preview .l8-time') » ($(Get-PlayerWhy))" }
        Save-Shot 'player-webm-playing'
        Reset-PlayerKeys
    }
    Step 'Ctrl Q on an MP4 (H.264): played where WebView2 reads it, the card otherwise' {
        Reset-PlayerKeys
        Assert-That ([bool](Get-State).preview) 'the quick view is not open'
        Set-Cursor 'clip.mp4'
        $seen = Wait-Until 'the MP4 has its length, or the card' 15 {
            if ((Get-Text '.hold-preview .hold-view-note') -eq $PlayerNotRead) { 'card' }
            elseif ((Get-Text '.hold-preview .l8-time') -match '^0:00 / 0:0[23]$') { 'played' }
        }
        Save-Shot "player-mp4-$seen"
        if ($seen -eq 'card') { Add-Warning 'WebView2 does not read H.264 on this machine (no Media Foundation?): the MP4 shows the card' }
        else { Assert-That ((Get-PlayerVideo).paused -eq $true) 'the MP4 plays by itself' }
    }
    Step 'Ctrl Q on an AVI: the card « Cet aperçu ne lit pas ce format. »' {
        Reset-PlayerKeys
        Assert-That ([bool](Get-State).preview) 'the quick view is not open'
        Set-Cursor 'clip.avi'
        [void](Wait-Until 'the card is shown' 10 { (Get-Text '.hold-preview .hold-view-note') -eq $PlayerNotRead })
        Assert-That ($null -eq (Get-PlayerVideo)) 'a video is drawn for the AVI'
        Save-Shot 'player-avi-card'
        Send-Keys 'Ctrl+Q'
        [void](Wait-Until 'the quick view is closed' 5 { -not (Get-State).preview })
    }

    # (the quick view closed and the folder's tab too, whatever failed: the next checks count the tabs)
    if ($script:PlayerOpened) {
        try {
            if (Read-Page "!!document.activeElement?.closest('.hold-preview')") { Send-Keys 'Escape' }
            Reset-Panes
        }
        catch { Write-Host "the player folder's tab: $_" }
    }
}
