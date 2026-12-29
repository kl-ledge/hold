# Installs the built Hold, starts it, drives its real window with key presses (and the buttons
# of the cards, which only a click reaches) and checks what
# comes out: on the disk, in its trace, in its page and in the pixels of the screen.
#
#   pwsh tools/smoke/smoke.ps1 -Installer <Hold_x.y.z_x64-setup.exe> -Out <folder>
#
# For a throwaway Windows (.github/workflows/build-windows.yml): it installs Hold for the
# current user, changes the screen's size and takes the keyboard. Refused elsewhere unless
# -Anywhere is given, and then without the checks that use the account's own settings, or that
# update and uninstall Hold. Every check runs even after another failed; the exit code is 1 if one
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

# One hold.exe runs. A hold.exe that has just ended can still be listed for a moment after its
# WaitForExit: the count is waited for, a few seconds, and said when it never comes to one.
function Assert-OneHold {
    $until = [datetime]::UtcNow.AddSeconds(5)
    while (($count = @(Get-Process hold -ErrorAction Ignore).Count) -ne 1) {
        if ([datetime]::UtcNow -gt $until) { throw "there is not one hold.exe after 5 s, but $count" }
        Start-Sleep -Milliseconds 100
    }
}

# A fault of Hold known not to stop a release: said, never a failure.
function Add-Warning([string]$Message) {
    $script:Warnings.Add($Message)
    Write-Host "::warning title=Smoke::$Message"
}

function Step([string]$Name, [scriptblock]$Body) {
    $before = $script:Shots.Count
    $script:Run.Since = [datetime]::UtcNow
    $script:Run.Check = $Name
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
. (Join-Path $PSScriptRoot 'agents.ps1')
. (Join-Path $PSScriptRoot 'compare.ps1')
. (Join-Path $PSScriptRoot 'mouse.ps1')
. (Join-Path $PSScriptRoot 'dnd.ps1')
. (Join-Path $PSScriptRoot 'player.ps1')
. (Join-Path $PSScriptRoot 'links.ps1')
. (Join-Path $PSScriptRoot 'news.ps1')
. (Join-Path $PSScriptRoot 'installer.ps1')
. (Join-Path $PSScriptRoot 'limit.ps1')

# ---- starting and closing ------------------------------------------------------------

# Starts Hold with settings of its own: $AppData takes the place of %APPDATA%, and its « Local »
# the place of %LOCALAPPDATA%, so that the copies' journals (lot 8), the thumbnails and the index
# stay under $Work: a copy cut short here never waits on a card in the account's own Hold.
function Get-LocalAppData([string]$AppData) { Join-Path $AppData 'Local' }

function Start-Hold([string]$Name, [string]$AppData) {
    New-Item -ItemType Directory -Force $AppData | Out-Null
    $script:TraceFile = Join-Path $AppData 'Hold\trace.log'
    $script:Stderr = Join-Path $Out "$Name-stderr.log"
    $environment = @{ APPDATA = $AppData; LOCALAPPDATA = (Get-LocalAppData $AppData); HOLD_TRACE = '1'; RUST_BACKTRACE = '1' }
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

# Starts hold.exe while Hold is open: it hands its arguments over and ends.
function Invoke-SecondLaunch([string]$Arguments) {
    $more = if ($Arguments) { @{ ArgumentList = $Arguments } } else { @{} }
    $second = Start-Process $Exe -PassThru -Environment @{ APPDATA = $AppData; LOCALAPPDATA = (Get-LocalAppData $AppData) } @more
    [void]$second.Handle
    Assert-That ($second.WaitForExit(15000)) 'the second hold.exe still runs after 15 s'
    Assert-OneHold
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
    if ($script:Hold -and -not $script:Hold.HasExited) { $script:Hold.Kill($true); [void]$script:Hold.WaitForExit(15000) }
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
        if ($s.viewer -or $s.dialog -or $s.ops.question -or $s.link -or (Test-Panel)) { Send-Keys 'Escape' }
        elseif ($s.preview) { Send-Keys 'Ctrl+Q' }
        elseif ($s.diskUsage) { Send-Keys 'Ctrl+Shift+U' }
        elseif ($s.activePane -ne 0) { Send-Keys 'Tab' }
        # (a tab that « Montrer » or a second launch opened: going up from it would never come to the folder)
        elseif ($t.path -ne $F.Left -and @($s.panes[0].tabs).Count -gt 1) { Send-Keys 'Ctrl+W' }
        elseif ($t.path -ne $F.Left) { Send-Keys 'Back' }
        else { return }
        Start-Sleep -Milliseconds 400
    }
    throw 'the left pane does not come back to its folder'
}

# Takes the active pane to a folder by the command line (`cd`).
function Open-Folder([string]$Path) {
    Send-Keys 'Ctrl+Slash'
    [void](Wait-Until 'the command line has the keyboard' 5 { Read-Page "!!document.activeElement?.closest('.hold-cmdline')" })
    Send-Text "cd $Path"
    [void](Wait-Until 'the text goes into the line' 5 { (Read-Page "document.querySelector('.hold-cmdline input').value") -eq "cd $Path" })
    Send-Keys 'Enter'
    Wait-Listed $Path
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

# Whether $Dir holds the files $Wanted (`Get-Tree`) and no other. One that goes while it is read
# (a temporary name, an undo): not yet.
function Test-Tree($Wanted, [string]$Dir) {
    try { -not (Compare-Object @($Wanted) @(Get-Tree $Dir)) } catch { $false }
}

# The names in a zip, as it stores them (a folder's ends with `/`). One being rewritten: none.
function Get-ZipEntries([string]$Path) {
    try {
        $zip = [System.IO.Compression.ZipFile]::OpenRead($Path)
        try { @($zip.Entries | ForEach-Object FullName | Sort-Object) } finally { $zip.Dispose() }
    } catch { @() }
}

# F5 on everything in the archive shown; the other pane's folder then holds the originals.
function Copy-Out([string]$Shot) {
    Send-Keys 'Ctrl+A'
    Send-Keys 'F5'
    [void](Wait-Until 'the copy window opens' 5 { (Get-State).dialog.kind -eq 'copy' })
    Save-Shot "$Shot-window"
    Send-Keys 'Enter'
    $wanted = @(Get-Tree $F.Originals) + @($RightBefore) | Sort-Object
    try { [void](Wait-Until 'every file is out' 30 { Test-Tree $wanted $F.Right }) }
    catch {
        $differences = Compare-Object $wanted @(Get-Tree $F.Right) | ForEach-Object { "$($_.SideIndicator) $($_.InputObject)" }
        throw "what was extracted is not what was packed: $($differences -join ' | ')"
    }
    [void](Wait-Until 'the operation is over' 10 { -not ((Get-State).ops.cards | Where-Object state -In 'running', 'waiting', 'asking') })
    Save-Shot $Shot
}

function Undo-Copy([string]$Shot) {
    Send-Keys 'Ctrl+Z'
    [void](Wait-Until 'Ctrl Z takes the extracted files away' 20 { Test-Tree $RightBefore $F.Right })
    Save-Shot $Shot
    $folders = @(Get-ChildItem -Directory $F.Right)
    Assert-That ($folders.Count -eq 0) "folders are left after Ctrl Z: $($folders.Name -join ', ')"
}

# ---- whole archives: Alt F5, Alt F9, Alt Maj F9 -----------------------------------------

function Get-Plain([string]$Text) { $Text -replace '[\u00a0\u202f]', ' ' }

function Get-Field { Read-Page "document.querySelector('.hold-modal-field')?.value ?? null" }

function Get-Format { Read-Page "document.querySelector('.hold-modal-select')?.selectedOptions[0].textContent ?? null" }

# What is directly in the right pane's folder must be repère.txt and $Names: no temporary file.
function Assert-OnlyRight([string[]]$Names) {
    $there = @(Get-ChildItem -Force $F.Right | ForEach-Object Name | Sort-Object)
    $wanted = @(@('repère.txt') + $Names | Sort-Object)
    Assert-That (($there -join '|') -eq ($wanted -join '|')) "in $($F.Right): $($there -join ', ') where $($wanted -join ', ') was expected"
}

# The left pane, its cursor on $Name, then the keys: the operation window $Kind opens.
function Open-Dialog([string]$Name, [string]$Keys, [string]$Kind) {
    Reset-Panes
    Set-Cursor $Name
    Send-Keys $Keys
    [void](Wait-Until "$Keys opens the window « $Kind »" 5 { (Get-State).dialog.kind -eq $Kind })
}

# The card whose title begins with $Title, once it is in $State.
function Wait-Card([string]$Title, [string]$State) {
    Wait-Until "a card « $Title… » is « $State »" 30 {
        (Get-State).ops.cards | Where-Object { $_.title.StartsWith($Title) -and $_.state -eq $State } | Select-Object -First 1
    }
}

# « Détails » of a card in error, which must name $File alone; the picture; then « Fermer ».
function Close-FailedCard($Card, [string]$File, [string]$Shot) {
    Invoke-CardButton $Card.title 'Détails'
    [void](Wait-Until 'the details unfold' 5 { Read-Page "!!document.querySelector('.hold-copy-errors li')" })
    Save-Shot $Shot
    $names = @(Read-Page "[...document.querySelectorAll('.hold-copy-error-name')].map((e) => e.textContent)")
    Assert-That ($names.Count -eq 1 -and (Split-Path -Leaf $names[0]) -eq $File) "the details name « $($names -join ', ') », $File expected"
    Close-Card $Card
}

function Close-Card($Card) {
    Invoke-CardButton $Card.title 'Fermer'
    [void](Wait-Until '« Fermer » takes the card away' 5 { -not ((Get-State).ops.cards | Where-Object id -EQ $Card.id) })
}

# The archive $Name of the right pane's folder begins with $Magic, and 7-Zip takes out of it
# `Un dossier` as it is in the left pane, but for $Missing.
function Assert-Packed([string]$Name, [byte[]]$Magic, [string]$Missing) {
    $archive = Join-Path $F.Right $Name
    [void](Wait-Until "$Name is made" 30 { Test-Path -LiteralPath $archive })
    Assert-OnlyRight $Name
    $first = [System.IO.File]::ReadAllBytes($archive)[0..($Magic.Count - 1)]
    Assert-That (($first -join ' ') -eq ($Magic -join ' ')) "$Name is of another format: it begins with $($first -join ' ')"
    $to = Join-Path $Work "sorti-$([guid]::NewGuid())"
    Invoke-SevenZip x '-y' "-o$to" $archive
    $roots = @(Get-ChildItem -Force $to | ForEach-Object Name)
    Assert-That (($roots -join '|') -eq 'Un dossier') "at the root of ${Name}: $($roots -join ', ')"
    $wanted = @(Get-Tree (Join-Path $F.Left 'Un dossier') | Where-Object { -not $Missing -or -not $_.StartsWith("$Missing ") })
    $differences = @(Compare-Object $wanted @(Get-Tree (Join-Path $to 'Un dossier')) | ForEach-Object { "$($_.SideIndicator) $($_.InputObject)" })
    Assert-That ($differences.Count -eq 0) "what $Name holds is not the folder: $($differences -join ' | ')"
}

# Alt F9 on $Archive: the files are then in the folder $Folder of the right pane.
function Expand-Whole([string]$Archive, [string]$Folder, $Wanted, [string]$Shot) {
    Open-Dialog $Archive 'Alt+F9' 'unpack'
    Assert-That ((Get-Field) -eq "$($F.Right)\") "the window proposes « $(Get-Field) »"
    Assert-That ((Get-Text '.hold-modal') -match 'plusieurs éléments à sa racine reçoit un dossier à son nom') 'the line on the folder is not there'
    Save-Shot "$Shot-window"
    Send-Keys 'Enter'
    $to = Join-Path $F.Right $Folder
    try { [void](Wait-Until "every file is in $Folder" 30 { Test-Tree $Wanted $to }) }
    catch {
        Assert-OnlyRight $Folder
        $differences = Compare-Object @($Wanted) @(Get-Tree $to) | ForEach-Object { "$($_.SideIndicator) $($_.InputObject)" }
        throw "what was extracted is not what was packed: $($differences -join ' | ')"
    }
    Save-Shot $Shot
    Assert-OnlyRight $Folder
}

# ---- a conflict -----------------------------------------------------------------------

function Read-File([string]$Path) { try { [System.IO.File]::ReadAllText($Path) } catch { $null } }

# F5 on conflit.txt, which the right pane's folder has too, and on $Also, marked with it: the
# question comes.
function Open-Conflict([string]$Shot, [string]$Also) {
    if ($Also) {
        Reset-Panes
        foreach ($name in 'conflit.txt', $Also) {
            Set-Cursor $name
            Send-Keys 'Space'
        }
        [void](Wait-Until 'the two files are marked' 5 { (Get-Tab).marked -eq 2 })
    }
    Open-Dialog 'conflit.txt' 'F5' 'copy'
    Send-Keys 'Enter'
    [void](Wait-Until 'the conflict is asked' 10 { (Get-State).ops.question.kind -eq 'conflict' })
    [void](Wait-Until '« Ignorer » has the keyboard' 5 { (Get-Focused) -eq 'Ignorer' })
    Save-Shot $Shot
    Assert-That ((Read-File $Clash) -eq 'ancien') 'the file was replaced before the answer'
}

function Wait-Answered {
    [void](Wait-Until 'the question is answered and the copy over' 10 {
            $o = (Get-State).ops
            -not $o.question -and -not ($o.cards | Where-Object state -In 'running', 'waiting', 'asking')
        })
}

# ======================================================================================

# (the job has 20 min: enough is left to keep the pictures and the traces. A whole run takes about 5)
[void](Start-Limit 15 $script:Results $Out)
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
    # (what agents launch, and what starts the hold.exe beside it)
    $Mcp = Join-Path (Split-Path $Exe) 'hold-mcp.exe'
    Step 'the installer installs silently' {
        $code = Invoke-Setup $Installer '/S'
        Assert-That ($code -eq 0) "the installer's exit code is $code"
        Assert-That (Test-Path $Exe) "$Exe is not there"
        Assert-That (Test-Path $Mcp) "$Mcp is not there"
    }
    Step 'the licence and the notices are beside the program' {
        foreach ($name in 'LICENSE', 'NOTICE', 'THIRD-PARTY-NOTICES.txt') {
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
        $r = [Desk]::Inside($script:Window)
        $screen = [Desk]::Screen()
        if ($r.Left -lt 0 -or $r.Top -lt 0 -or $r.Right -gt $screen[0] -or $r.Bottom -gt $screen[1]) {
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
    $FirstSettings = @{
        version = 2
        window  = @{ x = 10; y = 10; width = [math]::Min(1180, $screen[0] - 20); height = [math]::Min(820, $screen[1] - 70); maximized = $false }
        session = @{
            split = $true; activePane = 0
            panes = @(@{ active = 0; tabs = @(@{ path = $F.Left }) }, @{ active = 0; tabs = @(@{ path = $F.Right }) })
        }
    }
    # (no Hold is that new: « Quoi de neuf » does not open over the checks and take their keys. Hold keeps the field in
    # what it writes, so the later starts on these settings, or on a copy of them, have it too)
    ConvertTo-Json -Depth 8 ($FirstSettings + @{ lastSeenVersion = '999.0.0' }) | Set-Content -Encoding utf8NoBOM (Join-Path $AppData 'Hold\settings.json')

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

    # ---- Utilisation du disque (Ctrl Maj U, lot 8): only on the runner's own folders ----
    $Measured = Join-Path $F.Left 'Un dossier'
    Step 'Ctrl Maj U measures « Un dossier » in the other pane' {
        Reset-Panes
        Set-Cursor 'Un dossier'
        Send-Keys 'Ctrl+Shift+U'
        [void](Wait-Until 'the measure is done' 15 { $u = (Get-State).diskUsage; $u -and -not $u.running })
        $u = (Get-State).diskUsage
        Assert-That ($u.path -eq $Measured) "the measure is of $($u.path)"
        $names = @($u.rows | ForEach-Object name)
        Assert-That (($names -join '|') -eq 'été|dedans.txt') "its rows are $($names -join ', ')"
        $bytes = (Get-ChildItem -Recurse -File $Measured | Measure-Object -Sum Length).Sum
        Assert-That ($u.total -eq $bytes -and $u.files -eq 2 -and $u.folders -eq 1) "total $($u.total) for $bytes, $($u.files) files, $($u.folders) folders"
        [void](Wait-Until 'the pane draws its rows and its map' 5 {
                (Read-Page "document.querySelectorAll('.l8-usage .l8-urow').length") -eq 2 -and (Read-Page "document.querySelectorAll('.l8-usage .l8-cell').length") -ge 1
            })
        Assert-That ((Get-Plain (Get-Text '.l8-usage-sum')) -match '2 fichiers, 1 dossier') "the sum says « $(Get-Text '.l8-usage-sum') »"
        Save-Shot 'disk-usage'
    }
    Step 'Tab gives it the keys: Enter goes into été, F8 does nothing, Back comes back' {
        Send-Keys 'Tab'
        [void](Wait-Until 'the measure has the keys' 5 { (Get-State).diskUsage.keys })
        Assert-That (Read-Page "!!document.querySelector('.l8-usage.is-keys')") 'its edge is not the coral one'
        Send-Keys 'Enter'
        [void](Wait-Until 'into été' 5 { $u = (Get-State).diskUsage; $u.path -eq (Join-Path $Measured 'été') -and $u.canGoUp })
        Assert-That ((@((Get-State).diskUsage.rows | ForEach-Object name) -join '|') -eq 'août.txt') 'été does not show août.txt'
        Save-Shot 'disk-usage-inside'
        # (decision 71: a key of the files does nothing while the measure has the keys)
        Send-Keys 'F8'
        Start-Sleep -Milliseconds 500
        $s = Get-State
        Assert-That (-not $s.dialog -and $s.diskUsage) 'F8 did something under the measure'
        Send-Keys 'Back'
        [void](Wait-Until 'back in « Un dossier », on été' 5 { $u = (Get-State).diskUsage; $u.path -eq $Measured -and $u.cursor -eq 0 -and -not $u.canGoUp })
    }
    Step 'Escape closes the measure and gives the pane back' {
        Send-Keys 'Escape'
        [void](Wait-Until 'the measure is closed' 5 { -not (Get-State).diskUsage -and -not (Read-Page "!!document.querySelector('.l8-usage')") })
        Assert-That ((Read-Page "document.querySelectorAll('.hold-pane').length") -eq 2) 'the pane does not come back'
        Save-Shot 'disk-usage-closed'
    }
    Step 'Arrêter stops a long measure and keeps what it found' {
        # (the runner's own C:\Windows, read only: hundreds of thousands of files, a walk of
        # seconds whatever the runner's speed. A tree made here ended in a blink, before the
        # click could stop it: run 51900138894)
        $big = $env:SystemRoot
        $root = Split-Path $big -Parent
        try {
            Reset-Panes
            Open-Folder $root
            Set-Cursor (Split-Path $big -Leaf)
            Send-Keys 'Ctrl+Shift+U'
            [void](Wait-Until 'the measure has found some files' 20 { $u = (Get-State).diskUsage; $u -and ($u.filesSoFar -gt 0 -or -not $u.running) })
            Assert-That ((Get-State).diskUsage.running) "the walk of $big ended before « Arrêter » could be clicked"
            Invoke-Button '.l8-usage' 'Arrêter'
            [void](Wait-Until 'the walk ends' 10 { -not (Get-State).diskUsage.running })
            $u = (Get-State).diskUsage
            Assert-That $u.stopped 'the walk ended without « Arrêter »'
            Assert-That ($u.filesSoFar -gt 0) "stopped with $($u.filesSoFar) files"
            Assert-That ((Get-Text '.l8-usage-notes') -match 'Mesure arrêtée') 'the pane does not say it was stopped'
            # (what it found stays shown: its folders, in the list and the map)
            [void](Wait-Until 'the pane shows what was found' 5 {
                    (Read-Page "document.querySelectorAll('.l8-usage .l8-urow').length") -ge 1 -and (Read-Page "document.querySelectorAll('.l8-usage .l8-cell').length") -ge 1
                })
            Save-Shot 'disk-usage-stopped'
        }
        # (pass or fail, the measure is closed and the left pane back in its folder: in run
        # 51900138894 the measure left open took the next step's Down. Backspace goes up, not
        # back: from C:\ only `cd` brings the pane home)
        finally {
            if ((Get-State).diskUsage) {
                Send-Keys 'Ctrl+Shift+U'
                [void](Wait-Until 'the measure is closed' 5 { -not (Get-State).diskUsage })
            }
            if ((Get-State).activePane -ne 0) {
                Send-Keys 'Tab'
                [void](Wait-Until 'the left pane is the active one' 5 { (Get-State).activePane -eq 0 })
            }
            if ((Get-Tab).path -ne $F.Left) { Open-Folder $F.Left }
            Reset-Panes
        }
        Write-Host "     stopped in $big with $($u.filesSoFar) files found"
    }
    Step 'a key right after 30 000 files are deleted moves the cursor at once' {
        Reset-Panes
        $many = Join-Path $F.Left 'beaucoup'
        foreach ($d in 1..60) {
            $dir = [System.IO.Directory]::CreateDirectory((Join-Path $many "d$d")).FullName
            foreach ($n in 1..500) { [System.IO.File]::Create((Join-Path $dir "f$n.txt")).Dispose() }
        }
        $on = @(Get-ChildItem $F.Left).Count
        try {
            [void](Wait-Until 'the pane lists « beaucoup »' 10 { $t = Get-Tab; $t.path -eq $F.Left -and $t.listing -eq 'ready' -and $t.rowCount -eq $on + 1 })
        }
        finally { Remove-Item -Recurse -Force $many }
        # (the Down is timed on a pane that has taken the deletion in: run 51895264829 began the
        # zip while it had not, and its first Down came after 5 s)
        [void](Wait-Until 'the pane no longer lists « beaucoup »' 30 {
                $t = Get-Tab; $t.path -eq $F.Left -and $t.listing -eq 'ready' -and $t.rowCount -eq $on
            })
        $t = Get-Tab
        $from = $t.cursor -lt $t.rowCount - 1 ? $t.cursor : 0
        if ($from -ne $t.cursor) { Send-Keys 'Home'; [void](Wait-Until 'the cursor is on the first row' 30 { (Get-Tab).cursor -eq 0 }) }
        $sent = [datetime]::UtcNow
        Send-Keys 'Down'
        [void](Wait-Until 'the cursor goes down' 30 { (Get-Tab).cursor -eq $from + 1 })
        $ms = [int]([datetime]::UtcNow - $sent).TotalMilliseconds
        Write-Host "     a Down after the deletion took $ms ms"
        if ($ms -gt 1500) { Add-Warning "a Down right after 30 000 files were deleted took $ms ms" }
    }

    # ---- the zip ----
    $Zip = Join-Path $F.Left 'archive.zip'
    $ZipHash = (Get-FileHash $Zip).Hash
    Step 'Enter goes into the zip' {
        Enter-Archive 'archive.zip'
        Save-Shot 'zip'
        $t = Get-Tab
        # (a zip is changed in place since lot 8, decision 221: no « lecture seule »)
        Assert-That ($t.archive -eq 'archive zip') "the path line says « $($t.archive) »"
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
    Step 'F8 inside the zip asks first, Annuler leaves the zip unchanged' {
        Set-Cursor 'texte.txt'
        Send-Keys 'F8'
        [void](Wait-Until 'the deletion is asked' 5 { (Get-State).dialog.kind -eq 'delete' })
        $asked = (Get-State).dialog.text
        Assert-That ($asked -eq 'Supprimer « texte.txt » de archive.zip ? Il ne va pas à la corbeille.') "the window says « $asked »"
        Save-Shot 'zip-delete-asked'
        Send-Keys 'Escape'
        [void](Wait-Until 'Escape closes the window' 5 { -not (Get-State).dialog })
        Assert-That ((Get-FileHash $Zip).Hash -eq $ZipHash) 'the zip changed'
    }
    Step 'F7 then F8 inside the zip change it in place, nothing left beside it' {
        # (the zip's own bytes are put back afterwards: the steps below compare it to $ZipHash)
        $kept = Join-Path (Split-Path $F.Left -Parent) 'archive-kept.zip'
        Copy-Item $Zip $kept -Force
        $entries = @(Get-ZipEntries $Zip)
        $beside = @(Get-ChildItem -Force $F.Left | ForEach-Object Name | Sort-Object) -join '|'
        Send-Keys 'F7'
        [void](Wait-Until 'the new folder window opens' 5 { (Get-State).dialog.kind -eq 'newFolder' })
        Send-Keys 'Ctrl+A'
        Send-Text 'neuf'
        [void](Wait-Until 'the name goes into the field' 5 { (Get-Field) -eq 'neuf' })
        Send-Keys 'Enter'
        [void](Wait-Until 'the zip holds the folder « neuf »' 30 { (Get-ZipEntries $Zip) -contains 'neuf/' })
        [void](Wait-Until 'the pane lists « neuf »' 10 { (Get-Tab).rowCount -eq 8 })
        Save-Shot 'zip-new-folder'
        Set-Cursor 'neuf'
        Send-Keys 'F8'
        [void](Wait-Until 'the deletion is asked' 5 { (Get-State).dialog.kind -eq 'delete' })
        [void](Wait-Until '« Supprimer » has the keyboard' 5 { (Get-Focused) -eq 'Supprimer' })
        Send-Keys 'Enter'
        $files = @($entries | Where-Object { -not $_.EndsWith('/') })
        [void](Wait-Until 'the zip holds its files and no « neuf »' 30 {
                $now = @(Get-ZipEntries $Zip)
                $now.Count -gt 0 -and -not ($now | Where-Object { $_.StartsWith('neuf') }) -and
                -not (Compare-Object $files @($now | Where-Object { -not $_.EndsWith('/') }))
            })
        [void](Wait-Until 'the pane no longer lists « neuf »' 10 { (Get-Tab).rowCount -eq 7 })
        Save-Shot 'zip-folder-deleted'
        $now = @(Get-ChildItem -Force $F.Left | ForEach-Object Name | Sort-Object) -join '|'
        Assert-That ($now -eq $beside) "beside the zip: $now where $beside was"
        Reset-Panes
        Copy-Item $kept $Zip -Force
        Remove-Item $kept
        Assert-That ((Get-FileHash $Zip).Hash -eq $ZipHash) 'the zip was not put back'
        Enter-Archive 'archive.zip'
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

    # ---- whole archives ----
    Step 'Alt F5 on a folder makes a zip, Ctrl Z takes it away' {
        Open-Dialog 'Un dossier' 'Alt+F5' 'compress'
        Assert-That ((Get-Field) -eq (Join-Path $F.Right 'Un dossier.zip')) "the window proposes « $(Get-Field) »"
        Assert-That ((Get-Format) -eq 'zip') "the format proposed is $(Get-Format)"
        Save-Shot 'compress-window'
        Send-Keys 'Enter'
        Assert-Packed 'Un dossier.zip' 0x50, 0x4B
        Save-Shot 'compressed-zip'
        Undo-Copy 'compressed-zip-undone'
    }
    Step 'Alt F5, a name typed, then 7z chosen with the keyboard: the name is kept' {
        Open-Dialog 'Un dossier' 'Alt+F5' 'compress'
        # (the name proposed is selected without its extension)
        Send-Text 'Mes fichiers été'
        [void](Wait-Until 'the name typed takes the place of the one proposed' 5 { (Get-Field) -eq (Join-Path $F.Right 'Mes fichiers été.zip') })
        Send-Keys 'Tab'
        Send-Keys 'Down'
        [void](Wait-Until 'the extension follows the format' 5 { (Get-Format) -eq '7z' -and (Get-Field) -eq (Join-Path $F.Right 'Mes fichiers été.7z') })
        Assert-That (Read-Page "document.activeElement === document.querySelector('.hold-modal-select')") 'the choice lost the keyboard'
        Save-Shot 'compress-window-7z'
        Send-Keys 'Enter'
        Assert-Packed 'Mes fichiers été.7z' 0x37, 0x7A, 0xBC, 0xAF
        Save-Shot 'compressed-7z'
        Undo-Copy 'compressed-7z-undone'
    }
    Step 'Alt F5 with a file in use: the card names it, the rest is packed' {
        $held = [System.IO.File]::Open((Join-Path $F.Left 'Un dossier\dedans.txt'), 'Open', 'ReadWrite', 'None')
        try {
            Open-Dialog 'Un dossier' 'Alt+F5' 'compress'
            Send-Keys 'Enter'
            $card = Wait-Card 'Compresser → Un dossier.zip' 'errors'
        }
        finally { $held.Dispose() }
        Assert-That ((Get-Plain $card.detail) -eq '1 élément non compressé') "the card says « $($card.detail) »"
        Assert-Packed 'Un dossier.zip' 0x50, 0x4B 'dedans.txt'
        Close-FailedCard $card 'dedans.txt' 'compress-card'
        Undo-Copy 'compress-card-undone'
    }
    Step 'Alt F9 on a zip with several roots: a folder of its name, Ctrl Z' {
        Expand-Whole 'archive.zip' 'archive' @(Get-Tree $F.Originals) 'unpack-several'
        Undo-Copy 'unpack-several-undone'
    }
    Step 'Alt F9 on a zip with one root: no other folder, Ctrl Z' {
        Expand-Whole 'une-racine.zip' (Split-Path -Leaf $F.Originals) @(Get-Tree $F.Originals) 'unpack-one'
        Undo-Copy 'unpack-one-undone'
    }
    Step 'Alt F9 on a zip with a damaged file: the card names it, the others are out' {
        $sound = @(Get-Tree $F.Originals | Where-Object { -not $_.StartsWith('texte.txt ') })
        Expand-Whole 'abimee.zip' 'abimee' $sound 'unpack-damaged'
        $card = Wait-Card 'Extraire abimee.zip → ' 'errors'
        Assert-That ((Get-Plain $card.detail) -eq '1 élément non extrait') "the card says « $($card.detail) »"
        Assert-That (Test-Tree $sound (Join-Path $F.Right 'abimee')) 'the damaged file was left on the disk'
        Close-FailedCard $card 'texte.txt' 'unpack-card'
        Undo-Copy 'unpack-damaged-undone'
    }
    Step 'Alt Maj F9 on a good zip: its card stays until « Fermer »' {
        Reset-Panes
        Set-Cursor 'archive.zip'
        Send-Keys 'Alt+Shift+F9'
        $card = Wait-Card 'Tester archive.zip' 'done'
        $files = @(Get-ChildItem -Recurse -File $F.Originals).Count
        Assert-That ((Get-Plain $card.detail) -eq "Archive en bon état : $files fichiers") "the card says « $($card.detail) »"
        # (a card that goes by itself does after 4 s)
        Start-Sleep -Seconds 6
        [void](Wait-Card 'Tester archive.zip' 'done')
        Save-Shot 'test-good-card'
        Close-Card $card
        Assert-OnlyRight @()
        Assert-That ((Get-FileHash $Zip).Hash -eq $ZipHash) 'the zip changed'
    }
    Step 'Alt Maj F9 on a zip with a damaged byte: « Détails » names the file' {
        Reset-Panes
        Set-Cursor 'abimee.zip'
        Send-Keys 'Alt+Shift+F9'
        $card = Wait-Card 'Tester abimee.zip' 'errors'
        Assert-That ((Get-Plain $card.detail) -eq '1 fichier abîmé') "the card says « $($card.detail) »"
        Close-FailedCard $card 'texte.txt' 'test-damaged-card'
        Assert-OnlyRight @()
    }

    # ---- the keyboard: letters, Ctrl /, Ctrl F, Ctrl W ----
    Step 'letters filter the pane, Ctrl / goes to the command line and keeps the filter' {
        Reset-Panes
        # (several times: two letters swapped on their way to Hold leave another filter, and only now and then)
        foreach ($turn in 1..5) {
            if ($turn -gt 1) {
                Send-Keys 'Escape'
                [void](Wait-Until 'Escape takes the filter away' 5 { -not (Get-Tab).filter })
            }
            Send-Text 'seul'
            # (`..` is a row)
            [void](Wait-Until "the pane shows seul.txt alone, time $turn" 5 { (Get-Tab).filter -eq 'seul' -and (Get-Tab).rowCount -eq 2 })
        }
        Save-Shot 'letters-filter'
        Send-Keys 'Ctrl+Slash'
        [void](Wait-Until 'the command line has the keyboard' 5 { Read-Page "!!document.activeElement?.closest('.hold-cmdline')" })
        Assert-That ((Get-Tab).filter -eq 'seul') 'the filter went'
        Send-Text 'cd'
        [void](Wait-Until 'the text goes into the line' 5 { (Read-Page "document.querySelector('.hold-cmdline input').value") -eq 'cd' })
        Save-Shot 'command-line'
        Send-Keys 'Escape'
        Send-Keys 'Ctrl+S'
        Send-Keys 'Escape'
        [void](Wait-Until 'the filter is taken away' 5 { -not (Get-Tab).filter })
    }
    Step 'Ctrl F finds in the folders under the open one, Tab goes everywhere and back' {
        Reset-Panes
        Send-Keys 'Ctrl+F'
        [void](Wait-Until 'the field searches the open folder' 5 { $s = (Get-State).search; $s.open -and $s.scope.path -eq $F.Left })
        Send-Text 'dedans'
        $found = { $s = (Get-State).search; $s.total -eq 1 -and $s.rows[0].name -eq 'dedans.txt' -and $s.indexLine -eq $F.Left }
        [void](Wait-Until 'dedans.txt is found under it' 15 $found)
        Save-Shot 'search-folder'
        Send-Keys 'Tab'
        [void](Wait-Until 'Tab searches everywhere' 5 { (Get-State).search.scope.everywhere })
        Assert-That (Read-Page "document.activeElement?.getAttribute('role') === 'searchbox'") 'the field lost the keyboard'
        Save-Shot 'search-everywhere'
        Send-Keys 'Tab'
        [void](Wait-Until 'Tab comes back to the folder' 15 $found)
        Send-Keys 'Escape'
        Send-Keys 'Escape'
        [void](Wait-Until 'the field is closed' 5 { -not (Get-State).search })
    }
    Step 'Ctrl W on the only tab closes the pane, Ctrl F11 brings it back' {
        Reset-Panes
        Send-Keys 'Tab'
        [void](Wait-Until 'the right pane is active' 5 { (Get-State).activePane -eq 1 })
        Send-Keys 'Ctrl+W'
        [void](Wait-Until 'one pane is left' 5 { @((Get-State).panes).Count -eq 1 })
        Assert-That ((Get-Tab).path -eq $F.Left) 'the left pane is not the one left'
        Save-Shot 'pane-closed'
        Send-Keys 'Ctrl+F11'
        [void](Wait-Until 'the right pane is back on its folder' 10 { $p = @((Get-State).panes); $p.Count -eq 2 -and $p[1].tab.path -eq $F.Right })
    }

    # ---- a copy onto a name already there ----
    $Clash = Join-Path $F.Right 'conflit.txt'
    [System.IO.File]::WriteAllText($Clash, 'ancien')
    Step 'F5 on two files, one already there, « Ignorer »: it stays, the other is copied' {
        $other = Join-Path $F.Right 'seul.txt'
        Open-Conflict 'conflict-window' 'seul.txt'
        # (or a copy cancelled would pass for one that went on)
        Assert-That (-not (Test-Path $other)) 'the other file was copied before the answer'
        Send-Keys 'Enter'
        [void](Wait-Until '« Ignorer » goes on with the other file' 10 { (Read-File $other) -eq 'seul' })
        Wait-Answered
        Assert-That ((Read-File $Clash) -eq 'ancien') 'the old file is not there any more'
        Save-Shot 'conflict-skipped'
        Assert-OnlyRight 'conflit.txt', 'seul.txt'
        Remove-Item $other
    }
    Step 'F5 again, « Remplacer », then Ctrl Z brings the old file back' {
        Open-Conflict 'conflict-window-again'
        Send-Keys 'Shift+Tab'
        [void](Wait-Until '« Remplacer » has the keyboard' 5 { (Get-Focused) -eq 'Remplacer' })
        Send-Keys 'Enter'
        [void](Wait-Until 'the new file is there' 10 { (Read-File $Clash) -eq 'nouveau' })
        Wait-Answered
        Save-Shot 'conflict-replaced'
        Assert-OnlyRight 'conflit.txt'
        Send-Keys 'Ctrl+Z'
        [void](Wait-Until 'Ctrl Z brings the old file back' 20 { (Read-File $Clash) -eq 'ancien' })
        Save-Shot 'conflict-undone'
        Assert-OnlyRight 'conflit.txt'
        Assert-That ((Read-File (Join-Path $F.Left 'conflit.txt')) -eq 'nouveau') 'the file copied changed'
    }
    Remove-Item -ErrorAction Ignore $Clash

    # ---- « Comparer les dossiers », on two folders of its own ----
    Test-Compare $Work
    # ---- « Créer un lien » (lot 8): Ctrl Maj F5, two shortcuts ----
    Test-Links $Work

    # ---- the mouse: its side buttons, a drag that marks ----
    Test-Mouse $Work

    # ---- the quick view's player (lot 8, PR 17): a WebM played, an MP4, an AVI's card ----
    Test-Player $Work

    # ---- drag and drop (lot 8, PR 15): inside Hold, Échap, the right button, Explorer, the Desktop, Outlook ----
    # (on the runner only: it moves the real pointer, drops on the Desktop and opens Outlook; -Anywhere is not enough)
    if ($env:GITHUB_ACTIONS) { Test-DragDrop $Work }
    else { Write-Host 'drag and drop: checked on the runner only (it uses the real pointer, the Desktop and Outlook)' }

    # ---- an agent, over hold-mcp.exe ----
    try { Test-Agents $Mcp $Work }
    finally {
        Stop-Agent
        # (a check that failed leaves it open, over the next ones)
        try { Close-Panel } catch { Write-Host "the agents' panel: $_" }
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
    Step 'a second launch hands over to the Hold that is open' {
        $asked = Join-Path $Work 'demandé, ici'
        New-Item -ItemType Directory $asked | Out-Null
        foreach ($name in 'a.txt', 'été 2.txt', 'z.txt') { Set-Content (Join-Path $asked $name) $name }
        $before = Get-State
        $count = $before.panes[$before.activePane].tabs.Count
        Invoke-SecondLaunch "`"$asked`""
        Wait-Listed $asked
        Assert-That ((Get-State).panes[$before.activePane].tabs.Count -eq $count + 1) 'the folder did not get one tab of its own'
        Invoke-SecondLaunch "--select `"$(Join-Path $asked 'été 2.txt')`""
        [void](Wait-Until 'the cursor is on the file asked' 10 { (Get-Tab).cursorName -eq 'été 2.txt' })
        $s = Get-State
        Assert-That ($s.panes[$s.activePane].tabs.Count -eq $count + 1) 'the tab on the folder was not taken'
        [void][Desk]::ShowWindow($script:Window, 6)
        Invoke-SecondLaunch
        [void](Wait-Until 'Hold is back in front' 10 { -not [Desk]::IsIconic($script:Window) })
        Assert-Front
        Save-Shot 'second-launch'
        Send-Keys 'Ctrl+W'
        [void](Wait-Until 'its tab closes' 5 { $s = Get-State; $s.panes[$s.activePane].tabs.Count -eq $count })
    }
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

    Step 'started again while it closes: the new one waits, then opens' {
        Start-Hold 'closing' $AppData
        $closing = $script:Hold
        Assert-That ($closing.CloseMainWindow()) 'the window does not take the close message'
        Start-Hold 'relaunched' $AppData
        Assert-That ($closing.WaitForExit(15000)) 'the first Hold still runs'
        Assert-That (-not $script:Hold.HasExited) 'the second Hold ended'
        Assert-That ($script:Hold.CloseMainWindow()) 'the window does not take the close message'
        Assert-Closed
        Assert-NoPanic
    }
    Stop-Leftover

    # ---- « Quoi de neuf », on settings without the field ----
    Test-News $Exe $Repo $Work $FirstSettings

    # ---- Windows shuts down ----
    # (its messages, sent to Hold's windows: the runner itself cannot be shut down)
    $big = Join-Path $Work 'arrêt'
    New-Item -ItemType Directory $big | Out-Null
    $stream = [System.IO.File]::Create((Join-Path $big 'gros.bin'))
    try { $stream.SetLength(400MB) } finally { $stream.Dispose() }
    $settings = Join-Path $AppData 'Hold\settings.json'
    $json = Get-Content $settings -Raw | ConvertFrom-Json -AsHashtable
    $json.copies = @{ speedLimit = 5; verify = $false }
    ConvertTo-Json -Depth 40 $json | Set-Content -Encoding utf8NoBOM $settings
    $BeforeEnd = @(Get-Tree $F.Right)
    function Get-Part { Get-ChildItem -Force $F.Right -Filter '*.holdpart' }
    Step 'Windows asks to shut down during a copy: Hold says why not, and the copy goes on' {
        Start-DrivenHold 'session' $AppData
        [void](Wait-Until 'Hold answers' 15 { (Get-State).panes.Count -eq 2 })
        Assert-That ([Desk]::EndSession($script:Hold.Id, 0x11, 0) -eq 1) 'Hold refuses with nothing under way'
        if ((Get-State).activePane -ne 0) { Send-Keys 'Tab' }
        Invoke-SecondLaunch "`"$big`""
        Wait-Listed $big
        Set-Cursor 'gros.bin'
        Send-Keys 'F5'
        [void](Wait-Until 'the copy window opens' 5 { (Get-State).dialog.kind -eq 'copy' })
        Send-Keys 'Enter'
        [void](Wait-Until 'the copy is under way, under a temporary name' 15 { Get-Part })
        Assert-That (-not (Test-Path (Join-Path $F.Right 'gros.bin'))) 'a file that is not whole has its name'
        Save-Shot 'temporary-name'
        Assert-That ([Desk]::EndSession($script:Hold.Id, 0x11, 0) -eq 0) 'Hold lets Windows shut down'
        $why = [Desk]::BlockReason($script:Window)
        Assert-That ($why -eq 'Des opérations sont en cours. Si vous arrêtez maintenant, elles resteront incomplètes.') "Windows is told: « $why »"
        [void][Desk]::EndSession($script:Hold.Id, 0x16, 0)
        Assert-That ($null -eq [Desk]::BlockReason($script:Window)) 'the reason stays once the person gave up'
        Assert-That ([bool](Get-Part)) 'the copy did not go on'
    }
    Disconnect-Page
    Step 'Windows shuts down all the same: Hold ends, nothing of the copy is left' {
        Assert-That ([bool](Get-Part)) 'no copy is under way'
        [void][Desk]::EndSession($script:Hold.Id, 0x16, 1)
        Assert-That ($script:Hold.WaitForExit(6000)) 'Hold still runs after 6 s'
        Assert-That (Test-Tree $BeforeEnd $F.Right) "left: $((Get-ChildItem -Force $F.Right).Name -join ', ')"
        Assert-That ((Get-Item (Join-Path $big 'gros.bin')).Length -eq 400MB) 'the original changed'
        Assert-NoPanic
    }
    Stop-Leftover
    Save-Trace 'session'

    # ---- a copy cut short (lot 8): Hold killed during a copy, started again, the copy resumed ----
    $cutFrom = Join-Path $Work 'coupée'
    New-Item -ItemType Directory $cutFrom | Out-Null
    $stream = [System.IO.File]::Create((Join-Path $cutFrom 'coupe.bin'))
    try { $stream.SetLength(200MB) } finally { $stream.Dispose() }
    $cutTo = Join-Path $F.Right 'coupe.bin'
    function Set-Limit($Limit) {
        $json = Get-Content $settings -Raw | ConvertFrom-Json -AsHashtable
        $json.copies = @{ speedLimit = $Limit; verify = $true }
        ConvertTo-Json -Depth 40 $json | Set-Content -Encoding utf8NoBOM $settings
    }
    Set-Limit 5
    Step 'Hold killed during a copy: started again, the copy waits on a card « coupée », and nothing starts by itself' {
        Start-DrivenHold 'cut' $AppData
        [void](Wait-Until 'Hold answers' 15 { (Get-State).panes.Count -eq 2 })
        if ((Get-State).activePane -ne 0) { Send-Keys 'Tab' }
        Invoke-SecondLaunch "`"$cutFrom`""
        Wait-Listed $cutFrom
        Set-Cursor 'coupe.bin'
        Send-Keys 'F5'
        [void](Wait-Until 'the copy window opens' 5 { (Get-State).dialog.kind -eq 'copy' })
        Send-Keys 'Enter'
        [void](Wait-Until 'the copy is under way, under a temporary name' 15 { Get-Part })
        Disconnect-Page
        Stop-Process -Force -Id $script:Hold.Id
        Assert-That ($script:Hold.WaitForExit(10000)) 'Hold still runs after it was killed'
        $part = (Get-Part | Select-Object -First 1).Length
        # (the rest at full speed)
        Set-Limit $null
        Start-DrivenHold 'cut-again' $AppData
        # (the copy Windows' shut down cut short above may wait on its own card)
        $script:Cut = Wait-Until 'the cut copy is on a card' 30 { (Get-State).ops.cut | Where-Object { $_.title.StartsWith('coupe.bin') } | Select-Object -First 1 }
        $ops = (Get-State).ops
        Assert-That ($ops.window -eq 'open') "the copies window is « $($ops.window) »"
        Assert-That ($script:Cut.status -eq 'coupée') "the card says « $($script:Cut.status) »"
        Assert-That ($null -ne $ops.cutNote) 'no note above the cut copies'
        Save-Shot 'cut-card'
        Start-Sleep -Seconds 2
        Assert-That (@((Get-State).ops.cards).Count -eq 0) 'a copy started by itself'
        Assert-That (-not (Test-Path $cutTo)) 'the file has its name before the copy ended'
        $now = (Get-Part | Select-Object -First 1).Length
        Assert-That ($now -eq $part) "the temporary file grew by itself: $part, then $now"
    }
    Step '« Reprendre »: the copy goes on and ends, the file is whole' {
        Invoke-CardButton $script:Cut.title 'Reprendre'
        [void](Wait-Until 'the copy ends' 120 { (Test-Path $cutTo) -and -not (Get-Part) })
        Assert-That ((Get-Item $cutTo).Length -eq 200MB) "the copy has $((Get-Item $cutTo).Length) bytes"
        Assert-That ((Get-Item (Join-Path $cutFrom 'coupe.bin')).Length -eq 200MB) 'the original changed'
        [void](Wait-Until 'the card « coupée » goes' 10 { -not ((Get-State).ops.cut | Where-Object id -EQ $script:Cut.id) })
        Save-Shot 'cut-resumed'
        Assert-NoPanic
    }
    Disconnect-Page
    Stop-Leftover
    Save-Trace 'cut'

    # ---- the account's own Hold: started by an agent's call, updated, uninstalled ----
    # (the desktop gives the Hold it starts the account's environment, %APPDATA% included)
    if ($env:GITHUB_ACTIONS -and $env:RUNNER_ENVIRONMENT -eq 'github-hosted') {
        $own = Join-Path $env:APPDATA 'Hold\settings.json'
        $kept = "$own.before-smoke"
        New-Item -ItemType Directory -Force (Split-Path $own) | Out-Null
        # (one already there is from a run cut short: it is the account's)
        if ((Test-Path $own) -and -not (Test-Path $kept)) { Copy-Item $own $kept }
        # (the desktop reads them again as they change: Hold logs, and closes 5 s after the last agent)
        [Environment]::SetEnvironmentVariable('HOLD_TRACE', '1', 'User')
        [Environment]::SetEnvironmentVariable('HOLD_IDLE_EXIT', '5', 'User')
        Start-Sleep -Seconds 2
        try {
            Test-Background $Mcp $Exe $AppData $Work
            Test-Installer $Installer $Mcp $Exe $Work
        }
        finally {
            foreach ($name in 'HOLD_TRACE', 'HOLD_IDLE_EXIT') { [Environment]::SetEnvironmentVariable($name, $null, 'User') }
            try { Stop-Agent } catch { Write-Host "the agent: $_" }
            try { Stop-Other } catch { Write-Host "the other program: $_" }
            Get-Process hold -ErrorAction Ignore | Stop-Process -Force
            if (Test-Path $kept) { Move-Item -Force $kept $own }
            else { Remove-Item $own -ErrorAction Ignore }
        }
    }
    else {
        Step 'left out: Hold closed, updated, uninstalled' {
            Add-Warning "not a runner of GitHub's: these checks replace the account's settings and uninstall its Hold"
        }
    }
}
catch {
    # (the run itself broke, outside a check)
    $script:Results.Add([pscustomobject]@{ check = 'the run goes to its end'; passed = $false; failure = "$_ $($_.ScriptStackTrace)"; warnings = @(); shots = @() })
    Write-Host "::error title=Smoke::$_"
}
finally {
    Stop-Leftover
    if ($script:TraceFile) { Save-Trace 'last' }
    $script:Run.Over = $true
    Write-Results $script:Results $Out
}

$failed = @($script:Results | Where-Object { -not $_.passed }).Count
Write-Host "$($script:Results.Count) checks, $failed failed"
exit ($failed ? 1 : 0)
