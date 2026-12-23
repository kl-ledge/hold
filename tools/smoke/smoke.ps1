# Installs the built Hold, starts it, drives its real window with key presses and checks what
# comes out: on the disk, in its trace, in its page and in the pixels of the screen.
#
#   pwsh tools/smoke/smoke.ps1 -Installer <Hold_x.y.z_x64-setup.exe> -Out <folder>
#
# For a throwaway Windows (.github/workflows/build-windows.yml): it installs Hold for the
# current user, changes the screen's size and takes the keyboard. Refused elsewhere unless
# -Anywhere is given. Every check runs even after another failed; the exit code is 1 if one
# did. <folder> gets a numbered picture of the screen for each gesture, Hold's trace, what it
# wrote to stderr, what its page logged, and results.json.

param(
    [Parameter(Mandatory)][string]$Installer,
    [Parameter(Mandatory)][string]$Out,
    [switch]$Anywhere
)

$ErrorActionPreference = 'Stop'
if (-not $env:GITHUB_ACTIONS -and -not $Anywhere) {
    throw 'This installs Hold and takes the keyboard: it is meant for a CI runner.'
}

New-Item -ItemType Directory -Force $Out | Out-Null
$Out = (Resolve-Path $Out).Path
$Repo = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
$Work = Join-Path ($env:RUNNER_TEMP ?? $env:TEMP) 'hold-smoke'
$HoldTemp = Join-Path ([System.IO.Path]::GetTempPath()) 'Hold'
$Password = 'sésame 42'
$Port = 9333

$script:Results = [System.Collections.Generic.List[object]]::new()
$script:Shots = [System.Collections.Generic.List[string]]::new()
$script:Warnings = [System.Collections.Generic.List[string]]::new()
$script:Hold = $null
$script:Window = [IntPtr]::Zero

function Wait-Until([string]$What, [double]$Seconds, [scriptblock]$Test) {
    $until = [datetime]::UtcNow.AddSeconds($Seconds)
    while ($true) {
        $value = & $Test
        if ($value) { return $value }
        if ([datetime]::UtcNow -gt $until) { throw "after $Seconds s, still not true: $What" }
        Start-Sleep -Milliseconds 100
    }
}

function Assert-That([bool]$Condition, [string]$Message) { if (-not $Condition) { throw $Message } }

# A fault of Hold known not to stop a release: said, never a failure.
function Add-Warning([string]$Message) {
    $script:Warnings.Add($Message)
    Write-Host "::warning title=Smoke::$Message"
}

function Step([string]$Name, [scriptblock]$Body) {
    $before = $script:Shots.Count
    $script:Warnings.Clear()
    $failure = $null
    try { & $Body | Out-Host }
    catch {
        $failure = "$($_.Exception.Message) (line $($_.InvocationInfo.ScriptLineNumber))"
        try { Save-Shot 'failure' } catch { Write-Host "no picture: $_" }
    }
    $shots = @($script:Shots | Select-Object -Skip $before)
    $script:Results.Add([pscustomobject]@{ check = $Name; passed = -not $failure; failure = $failure; warnings = @($script:Warnings); shots = $shots })
    if ($failure) { Write-Host "::error title=Smoke::$Name : $failure" } else { Write-Host "ok   $Name" }
}

. (Join-Path $PSScriptRoot 'desktop.ps1')
. (Join-Path $PSScriptRoot 'page.ps1')
. (Join-Path $PSScriptRoot 'fixtures.ps1')

# ---- starting and closing ------------------------------------------------------------

# Starts Hold with settings of its own: $AppData takes the place of %APPDATA%.
function Start-Hold([string]$Name, [string]$AppData) {
    New-Item -ItemType Directory -Force $AppData | Out-Null
    $script:TraceFile = Join-Path $AppData 'Hold\trace.log'
    $script:Stderr = Join-Path $Out "$Name-stderr.log"
    $environment = @{ APPDATA = $AppData; HOLD_TRACE = '1'; RUST_BACKTRACE = '1' }
    $script:Hold = Start-Process $Exe -PassThru -Environment $environment -RedirectStandardError $script:Stderr
    # (the exit code is only kept for who holds the handle)
    [void]$script:Hold.Handle
    $script:Window = Wait-Until 'Hold has a window' 30 {
        $script:Hold.Refresh()
        if ($script:Hold.HasExited) { throw "Hold ended by itself, exit code $($script:Hold.ExitCode)" }
        ([Desk]::Windows($script:Hold.Id) | Where-Object { $_[1] -and $_[2] -gt 400 -and $_[4] -eq 'Hold' } | Select-Object -First 1)?[0]
    }
}

# Starts Hold with its page open to page.ps1. WebView2 takes the port from a policy of the
# machine, removed as soon as it is read: Hold's own arguments stay as they are.
function Start-DrivenHold([string]$Name, [string]$AppData) {
    $policy = 'HKLM:\SOFTWARE\Policies\Microsoft\Edge\WebView2\AdditionalBrowserArguments'
    [void](New-Item -Force $policy)
    Set-ItemProperty $policy 'hold.exe' "--remote-debugging-port=$Port"
    try {
        Start-Hold $Name $AppData
        Connect-Page $Port
    }
    finally {
        Remove-Item -Force $policy
        Get-WebViews | Select-Object -First 1 | ForEach-Object { Write-Host "web view: $($_.CommandLine)" }
    }
}

function Get-Trace { if (Test-Path $script:TraceFile) { Get-Content $script:TraceFile -Encoding utf8 } }

function Assert-NoPanic {
    $said = @(Get-Content $script:Stderr -Encoding utf8) + @(Get-Trace)
    $panics = @($said | Select-String 'panicked at')
    Assert-That ($panics.Count -eq 0) "Hold panicked: $($panics -join ' | ')"
}

function Get-WebViews {
    @(Get-CimInstance Win32_Process -Filter "Name='msedgewebview2.exe'" | Where-Object CommandLine -Match 'dev\.hold\.app')
}

# Hold was asked to close: it ends by itself, with its web views, and leaves no copy.
function Assert-Closed {
    Assert-That ($script:Hold.WaitForExit(15000)) 'Hold still runs 15 s after it was asked to close'
    Assert-That ($script:Hold.ExitCode -eq 0) "Hold's exit code is $($script:Hold.ExitCode)"
    [void](Wait-Until 'no web view of Hold is left' 15 { (Get-WebViews).Count -eq 0 })
    Assert-That (-not (Get-Process hold -ErrorAction Ignore)) 'a hold.exe is left'
    $left = @(Get-ChildItem -Recurse -File -Force $HoldTemp -ErrorAction Ignore)
    Assert-That ($left.Count -eq 0) "left in $HoldTemp : $($left.FullName -join ', ')"
}

function Stop-Leftover {
    if ($script:Hold -and -not $script:Hold.HasExited) { $script:Hold.Kill($true); $script:Hold.WaitForExit() }
}

function Save-Trace([string]$Name) {
    if (Test-Path $script:TraceFile) { Copy-Item $script:TraceFile (Join-Path $Out "$Name-trace.log") }
}

# ---- moving about ---------------------------------------------------------------------

function Wait-Listed([string]$Path) {
    [void](Wait-Until "the pane lists $Path (it is at $((Get-Tab).path))" 10 {
            $t = Get-Tab
            $t.path -eq $Path -and $t.listing -eq 'ready'
        })
}

function Set-Cursor([string]$Name) {
    Send-Keys 'Home'
    [void](Wait-Until 'the cursor is on the first row' 5 { (Get-Tab).cursor -eq 0 })
    while ($true) {
        $t = Get-Tab
        if ($t.cursorName -eq $Name) { return }
        Assert-That ($t.cursor -lt $t.rowCount - 1) "no row is « $Name » in $($t.path)"
        Send-Keys 'Down'
        [void](Wait-Until 'the cursor goes down' 5 { (Get-Tab).cursor -eq $t.cursor + 1 })
    }
}

# Closes what is open over the left pane and goes back to its folder.
function Reset-Panes {
    for ($i = 0; $i -lt 12; $i++) {
        $s = Get-State
        $t = $s.panes[$s.activePane].tab
        if ($s.viewer -or $s.dialog) { Send-Keys 'Escape' }
        elseif ($s.preview) { Send-Keys 'Ctrl+Q' }
        elseif ($s.activePane -ne 0) { Send-Keys 'Tab' }
        elseif ($t.path -ne $F.Left) { Send-Keys 'Back' }
        else { return }
        Start-Sleep -Milliseconds 400
    }
    throw 'the left pane does not come back to its folder'
}

function Enter-Archive([string]$Name) {
    Reset-Panes
    Set-Cursor $Name
    Send-Keys 'Enter'
    Wait-Listed (Join-Path $F.Left $Name)
}

# ---- what a preview shows -------------------------------------------------------------

# $Root: `.hold-preview` (Ctrl Q) or `.hold-viewer` (F3). Waits until the content is in the
# page, takes the picture, then looks at the picture itself.
function Assert-Shown([string]$Root, [string]$Kind, [string]$Shot) {
    switch ($Kind) {
        'text' {
            [void](Wait-Until 'the text is in the page' 10 { (Get-Text "$Root .hold-view-text") -match 'Première ligne' })
            Save-Shot $Shot
            Assert-That ((Get-Text "$Root .hold-view-text") -match 'é è à ç ù œ € « guillemets »') 'the accents are not read'
        }
        { $_ -in 'png', 'jpeg' } {
            [void](Wait-Until 'the image is loaded' 10 {
                    Read-Page "[...document.querySelectorAll('$Root .hold-view-image:not(.is-coming)')].some((i) => i.complete && i.naturalWidth === 640)"
                })
            Save-Shot $Shot
            $colours = $Kind -eq 'png' ? $PngColours : $JpegColours
            for ($i = 0; $i -lt 4; $i++) {
                Assert-Colour "$Root .hold-view-image" (0.15 + 0.7 * ($i % 2)) (0.15 + 0.7 * [math]::Floor($i / 2)) $colours[$i] "quarter $($i + 1) of the image"
            }
        }
        'pdf' {
            [void](Wait-Until 'the first page is loaded' 20 {
                    Read-Page "[...document.querySelectorAll('$Root .hold-page.is-loaded img.is-drawn')].some((i) => i.naturalWidth > 0)"
                })
            Save-Shot $Shot
            Assert-Colour "$Root .hold-page" 0.5 0.148 $PdfColours[0] 'the band of page 1'
            if ($Root -ne '.hold-viewer') { return }
            Send-Keys 'End'
            [void](Wait-Until 'the last page is loaded' 20 {
                    Read-Page "!!document.querySelector('$Root .hold-page.is-loaded[aria-label=`"Page 3 sur 3`"] img.is-drawn')"
                })
            Save-Shot "$Shot-end"
            Assert-Colour "$Root .hold-page[aria-label=`"Page 3 sur 3`"]" 0.046 0.9 $PdfColours[2] 'the stripe of page 3'
        }
    }
}

$Kinds = @(
    @{ Name = 'texte.txt'; Kind = 'text' }
    @{ Name = 'image.png'; Kind = 'png' }
    @{ Name = 'photo.jpg'; Kind = 'jpeg' }
    @{ Name = 'pages.pdf'; Kind = 'pdf' }
)

# ---- extracting -----------------------------------------------------------------------

# F5 on everything in the archive shown; the other pane's folder then holds the originals.
function Copy-Out([string]$Shot) {
    Send-Keys 'Ctrl+A'
    Send-Keys 'F5'
    [void](Wait-Until 'the copy window opens' 5 { (Get-State).dialog.kind -eq 'copy' })
    Save-Shot "$Shot-window"
    Send-Keys 'Enter'
    $wanted = @(Get-Tree $F.Originals) + @($RightBefore) | Sort-Object
    try { [void](Wait-Until 'every file is out' 30 { -not (Compare-Object $wanted @(Get-Tree $F.Right)) }) }
    catch {
        $differences = Compare-Object $wanted @(Get-Tree $F.Right) | ForEach-Object { "$($_.SideIndicator) $($_.InputObject)" }
        throw "what was extracted is not what was packed: $($differences -join ' | ')"
    }
    [void](Wait-Until 'the operation is over' 10 { -not ((Get-State).ops.cards | Where-Object state -In 'running', 'waiting', 'asking') })
    Save-Shot $Shot
}

function Undo-Copy([string]$Shot) {
    Send-Keys 'Ctrl+Z'
    [void](Wait-Until 'Ctrl Z takes the extracted files away' 20 { -not (Compare-Object $RightBefore @(Get-Tree $F.Right)) })
    Save-Shot $Shot
    $folders = @(Get-ChildItem -Directory $F.Right)
    Assert-That ($folders.Count -eq 0) "folders are left after Ctrl Z: $($folders.Name -join ', ')"
}

# ======================================================================================

try {
    if (Test-Path $Work) { Remove-Item -Recurse -Force $Work }
    New-Item -ItemType Directory $Work | Out-Null
    # (or the coordinates of the page and of the pictures would not be the same)
    [void][Desk]::SetProcessDpiAwarenessContext([IntPtr]-4)
    $sizes = [Desk]::Sizes()
    # (what a laptop's 1920x1080 at 150 % leaves: does the first window fit?)
    [void][Desk]::Resize(1280, 720)
    Write-Host "screen: $([Desk]::Screen() -join 'x'), can be $($sizes -join ' ')"
    Write-Host "Windows: $([Environment]::OSVersion.Version), $((Get-Culture).Name)"

    $Exe = Join-Path $env:LOCALAPPDATA 'Hold\hold.exe'
    Step 'the installer installs silently' {
        $setup = Start-Process $Installer '/S' -PassThru -Wait
        Assert-That ($setup.ExitCode -eq 0) "the installer's exit code is $($setup.ExitCode)"
        Assert-That (Test-Path $Exe) "$Exe is not there"
    }
    Step 'LICENSE and NOTICE are beside the program' {
        foreach ($name in 'LICENSE', 'NOTICE') {
            $there = Join-Path (Split-Path $Exe) $name
            Assert-That (Test-Path $there) "$name was not installed"
            Assert-That ((Get-FileHash $there).Hash -eq (Get-FileHash (Join-Path $Repo $name)).Hash) "$name is not the repository's"
        }
    }

    # ---- as a person starts it the first time: no settings, no debugging port ----
    Step 'first start: alive after 15 s, its window drawn' {
        Start-Hold 'first' (Join-Path $Work 'appdata-first')
        Start-Sleep -Seconds 15
        Assert-That (-not $script:Hold.HasExited) 'Hold ended by itself within 15 s'
        Assert-That ([Desk]::IsWindowVisible($script:Window)) 'the window is not visible'
        Assert-That ([Desk]::Title($script:Window) -eq 'Hold') "the window's title is « $([Desk]::Title($script:Window)) »"
        foreach ($w in [Desk]::Windows($script:Hold.Id)) { Write-Host "window: $($w -join ' ')" }
        Assert-Front
        Save-Shot 'first-start'
        $colours = Get-ColourCount
        Assert-That ($colours -gt 30) "the window is blank: $colours colours"
        $r = [Desk+RECT]::new()
        [void][Desk]::GetWindowRect($script:Window, [ref]$r)
        $screen = [Desk]::Screen()
        if ($r.Left -lt -8 -or $r.Top -lt 0 -or $r.Right -gt $screen[0] + 8 -or $r.Bottom -gt $screen[1]) {
            Add-Warning "the first window goes off the screen: ($($r.Left), $($r.Top)) to ($($r.Right), $($r.Bottom)) on $($screen -join 'x')"
        }
    }
    Step 'first start: a first snapshot in the trace, no panic' {
        $trace = @(Get-Trace)
        Assert-That ([bool]($trace -match '^trace: start to first rows')) 'no first rows in the trace'
        Assert-That ([bool]($trace -match '^trace: intent to snapshot')) 'no snapshot in the trace'
        Assert-NoPanic
    }
    Step 'first start: closed as by its close button, nothing is left' {
        Assert-That ($script:Hold.CloseMainWindow()) 'the window does not take the close message'
        Assert-Closed
    }
    Stop-Leftover
    Save-Trace 'first'

    # ---- two panes on the test files, driven ----
    [void][Desk]::Resize(1280, 1024)
    $screen = [Desk]::Screen()
    Write-Host "screen: $($screen -join 'x')"
    $F = New-Fixtures $Work $Password
    $RightBefore = @(Get-Tree $F.Right)
    $AppData = Join-Path $Work 'appdata'
    New-Item -ItemType Directory -Force (Join-Path $AppData 'Hold') | Out-Null
    @{
        version = 2
        window  = @{ x = 10; y = 10; width = [math]::Min(1180, $screen[0] - 20); height = [math]::Min(820, $screen[1] - 70); maximized = $false }
        session = @{
            split = $true; activePane = 0
            panes = @(@{ active = 0; tabs = @(@{ path = $F.Left }) }, @{ active = 0; tabs = @(@{ path = $F.Right }) })
        }
    } | ConvertTo-Json -Depth 8 | Set-Content -Encoding utf8NoBOM (Join-Path $AppData 'Hold\settings.json')

    Step 'both panes list their folder' {
        Start-DrivenHold 'driven' $AppData
        $wanted = @($F.Left, $F.Right)
        [void](Wait-Until 'both panes are listed' 15 {
                $s = Get-State
                $s.panes.Count -eq 2 -and -not (0..1 | Where-Object { $s.panes[$_].tab.path -ne $wanted[$_] -or $s.panes[$_].tab.listing -ne 'ready' })
            })
        Assert-Front
        Save-Shot 'two-panes'
        $rows = Read-Page "[...document.querySelectorAll('.hold-pane')].map((p) => p.querySelectorAll('.hold-row').length)"
        $s = Get-State
        foreach ($i in 0, 1) {
            # (`..` is a row)
            $on = @(Get-ChildItem $wanted[$i]).Count + 1
            Assert-That ($s.panes[$i].tab.rowCount -eq $on -and $rows[$i] -eq $on) "pane $($i + 1): $on rows expected, $($s.panes[$i].tab.rowCount) in the state, $($rows[$i]) drawn"
        }
    }
    if (-not $script:Socket) { throw 'Hold cannot be driven: the rest is not run' }
    Step 'the page has the keyboard without a click' {
        Assert-That (Read-Page 'document.hasFocus()') 'the page has no keyboard focus'
        Set-Cursor 'texte.txt'
    }

    foreach ($k in $Kinds) {
        Step "Ctrl Q on $($k.Name)" {
            Reset-Panes
            Set-Cursor $k.Name
            Send-Keys 'Ctrl+Q'
            Assert-Shown '.hold-preview' $k.Kind "quick-view-$($k.Kind)"
        }
    }
    Step 'Ctrl Q again closes the quick view' {
        Send-Keys 'Ctrl+Q'
        [void](Wait-Until 'the quick view is closed' 5 { -not (Get-State).preview })
        Save-Shot 'quick-view-closed'
    }
    foreach ($k in $Kinds) {
        Step "F3 on $($k.Name), then Escape" {
            Reset-Panes
            Set-Cursor $k.Name
            Send-Keys 'F3'
            Assert-Shown '.hold-viewer' $k.Kind "viewer-$($k.Kind)"
            Send-Keys 'Escape'
            [void](Wait-Until 'Escape closes the viewer' 5 { -not (Get-State).viewer -and -not (Read-Page "!!document.querySelector('.hold-viewer')") })
        }
    }
    Step 'after Escape the list is as before' { Save-Shot 'after-escape' }

    # ---- the zip ----
    $Zip = Join-Path $F.Left 'archive.zip'
    $ZipHash = (Get-FileHash $Zip).Hash
    Step 'Enter goes into the zip' {
        Enter-Archive 'archive.zip'
        Save-Shot 'zip'
        $t = Get-Tab
        Assert-That ($t.archive -eq 'archive zip, lecture seule') "the path line says « $($t.archive) »"
        Assert-That ($t.rowCount -eq 7) "$($t.rowCount) rows, 7 expected"
    }
    Step 'Ctrl Q on an image, then on a PDF inside the zip' {
        Set-Cursor 'image.png'
        Send-Keys 'Ctrl+Q'
        Assert-Shown '.hold-preview' 'png' 'zip-quick-view-png'
        Set-Cursor 'pages.pdf'
        Assert-Shown '.hold-preview' 'pdf' 'zip-quick-view-pdf'
        Send-Keys 'Ctrl+Q'
        [void](Wait-Until 'the quick view is closed' 5 { -not (Get-State).preview })
    }
    Step 'F3 on a PDF inside the zip, then Escape' {
        Set-Cursor 'pages.pdf'
        Send-Keys 'F3'
        Assert-Shown '.hold-viewer' 'pdf' 'zip-viewer-pdf'
        Send-Keys 'Escape'
        [void](Wait-Until 'Escape closes the viewer' 5 { -not (Get-State).viewer })
    }
    Step 'F5 takes the files out of the zip, the same as the originals' { Copy-Out 'zip-extracted' }
    Step 'Ctrl Z takes them away' { Undo-Copy 'zip-undone' }
    Step 'F8 inside the zip is refused, the zip unchanged' {
        Set-Cursor 'texte.txt'
        Send-Keys 'F8'
        [void](Wait-Until 'the refusal is shown' 5 { (Get-Text '.hold-alert') -eq 'Cette archive est en lecture seule.' })
        Save-Shot 'zip-delete-refused'
        Assert-That (-not (Get-State).dialog) 'a window opened'
        Assert-That ((Get-FileHash $Zip).Hash -eq $ZipHash) 'the zip changed'
    }
    Step 'Enter on a program inside the zip is refused, nothing starts' {
        Set-Cursor 'programme.exe'
        Send-Keys 'Enter'
        [void](Wait-Until 'the refusal is shown' 5 { (Get-Text '.hold-alert') -match "extrayez-le d'abord pour le lancer" })
        Start-Sleep -Seconds 2
        Save-Shot 'zip-program-refused'
        Assert-That (-not (Test-Path $F.Marker)) 'the program ran'
        Assert-That (-not (Get-Process programme -ErrorAction Ignore)) 'the program runs'
        $copies = @(Get-ChildItem -Recurse -File $HoldTemp -Filter 'programme*' -ErrorAction Ignore)
        Assert-That ($copies.Count -eq 0) "the program was extracted: $($copies.FullName)"
    }

    # ---- a plain 7z, then the encrypted one ----
    Step 'the 7z: Enter, F5, the same files, Ctrl Z' {
        Enter-Archive 'autre.7z'
        Copy-Out '7z-extracted'
        Undo-Copy '7z-undone'
    }
    Step 'the encrypted 7z asks for its password' {
        Reset-Panes
        Set-Cursor 'secret.7z'
        Send-Keys 'Enter'
        [void](Wait-Until 'the password window opens' 10 { (Get-State).dialog.kind -eq 'password' })
        Save-Shot 'password-window'
        Assert-That ((Read-Page "document.querySelector('.hold-modal-field').type") -eq 'password') 'the field is not masked'
    }
    Step 'a wrong password is refused' {
        Send-Text 'mauvais'
        Save-Shot 'password-typed'
        Send-Keys 'Enter'
        [void](Wait-Until 'the refusal is shown' 20 { (Get-Text '.hold-modal-refusal') -eq 'Mot de passe incorrect.' })
        Save-Shot 'password-refused'
        Assert-That ((Get-Tab).rowCount -le 1) 'the pane shows names of the archive'
    }
    Step 'the right password opens it' {
        Send-Text $Password
        Send-Keys 'Enter'
        [void](Wait-Until 'the password window closes' 20 { -not (Get-State).dialog })
        Wait-Listed (Join-Path $F.Left 'secret.7z')
        Save-Shot 'password-accepted'
        Assert-That ((Get-Tab).rowCount -eq 7) "$((Get-Tab).rowCount) rows, 7 expected"
    }
    Step 'the encrypted 7z: F5, the same files, Ctrl Z' {
        Copy-Out 'secret-extracted'
        Undo-Copy 'secret-undone'
    }

    # ---- a document opened from the zip, then the end ----
    Step 'Enter on a text inside the zip opens a read-only copy' {
        Enter-Archive 'archive.zip'
        Set-Cursor 'texte.txt'
        Send-Keys 'Enter'
        $script:Reader = Wait-Until 'a program shows texte.txt' 20 {
            Get-Process | Where-Object { $_.Id -ne $script:Hold.Id -and $_.MainWindowTitle -match 'texte' } | Select-Object -First 1
        }
        Save-Shot 'zip-document-opened'
        $copy = @(Get-ChildItem -Recurse -File $HoldTemp)
        Assert-That ($copy.Count -eq 1) "$($copy.Count) copies in $HoldTemp, 1 expected"
        Assert-That ($copy[0].IsReadOnly) 'the copy can be written'
    }
    if ($script:Reader) { Stop-Process -Id $script:Reader.Id }
    Step 'nothing failed in the page, no panic' {
        Assert-NoPanic
        $log = Join-Path $Out 'page.log'
        $said = if (Test-Path $log) { @(Get-Content $log | Where-Object { $_ -match '"level":"error"|Runtime\.exceptionThrown|"type":"error"' }) } else { @() }
        # (an icon that does not come leaves the mockup's page in its place)
        $icons = @(@(Get-Trace) -match '^trace: icon \S+ (404|timeout)')
        if ($icons) { Add-Warning "icons that did not come: $($icons -join ', ')" }
        $said = @($said | Where-Object { $_ -notmatch 'http://hold-icon\.localhost/.*404|404.*http://hold-icon\.localhost/' })
        Assert-That ($said.Count -eq 0) "the page logged $($said.Count) errors, see page.log: $($said | Select-Object -First 2)"
    }
    Disconnect-Page
    Step 'Alt F4 closes Hold, nothing is left' {
        Send-Keys 'Alt+F4'
        Assert-Closed
        Assert-NoPanic
        Assert-That (-not (Test-Path $F.Marker)) 'the program of the archive ran'
        Assert-That ((Get-FileHash $Zip).Hash -eq $ZipHash) 'the zip changed'
        $kept = Get-Content (Join-Path $AppData 'Hold\settings.json') -Raw | ConvertFrom-Json
        Assert-That ($kept.session.panes.Count -eq 2) 'the settings were not written'
    }
    Stop-Leftover
    Save-Trace 'driven'

    # ---- again, Windows' apps in dark: the session Hold wrote comes back ----
    Step 'started again in dark: back inside the zip, an image and a text drawn' {
        Set-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize' AppsUseLightTheme 0 -Type DWord
        Start-DrivenHold 'dark' $AppData
        [void](Wait-Until 'the left pane is back in the zip' 15 {
                $t = (Get-State).panes[0].tab
                $t.path -eq $Zip -and $t.listing -eq 'ready' -and $t.rowCount -eq 7
            })
        Assert-That (Read-Page "matchMedia('(prefers-color-scheme: dark)').matches") 'the page is not told of the dark theme'
        Set-Cursor 'image.png'
        Send-Keys 'Ctrl+Q'
        Assert-Shown '.hold-preview' 'png' 'dark-quick-view-png'
        Send-Keys 'Ctrl+Q'
        Set-Cursor 'texte.txt'
        Send-Keys 'F3'
        Assert-Shown '.hold-viewer' 'text' 'dark-viewer-text'
        Send-Keys 'Escape'
        [void](Wait-Until 'Escape closes the viewer' 5 { -not (Get-State).viewer })
    }
    Disconnect-Page
    Step 'closed again, nothing is left' {
        Send-Keys 'Alt+F4'
        Assert-Closed
        Assert-NoPanic
    }
    Stop-Leftover
}
catch {
    # (the run itself broke, outside a check)
    $script:Results.Add([pscustomobject]@{ check = 'the run goes to its end'; passed = $false; failure = "$_ $($_.ScriptStackTrace)"; warnings = @(); shots = @() })
    Write-Host "::error title=Smoke::$_"
}
finally {
    Stop-Leftover
    if ($script:TraceFile) { Save-Trace 'last' }
    ConvertTo-Json -Depth 5 -InputObject $script:Results | Set-Content -Encoding utf8NoBOM (Join-Path $Out 'results.json')
    $table = @('| | Check | Pictures |', '|---|---|---|') + @($script:Results | ForEach-Object {
            "| $($_.passed ? 'ok' : '**FAILED**') | $($_.check)$($_.failure ? " : $($_.failure -replace '\|', '/' -replace '\s+', ' ')" : '')$($_.warnings | ForEach-Object { "<br>warning: $($_ -replace '\|', '/')" }) | $($_.shots -join ', ') |"
        })
    $table | Out-Host
    if ($env:GITHUB_STEP_SUMMARY) { $table | Add-Content -Encoding utf8NoBOM $env:GITHUB_STEP_SUMMARY }
}

$failed = @($script:Results | Where-Object { -not $_.passed }).Count
Write-Host "$($script:Results.Count) checks, $failed failed"
exit ($failed ? 1 : 0)
