# Proves on a throwaway Windows that an installed Hold finds the released update, installs it at
# a click and restarts as it, with its settings; then that the old version still starts when it
# is installed again over the new one.
#
#   pwsh tools/smoke/update.ps1 -From 0.2.0 -To 0.3.0 -Out <folder>
#
# For a CI runner (.github/workflows/update-check.yml): it installs Hold for the current user
# from the repository's releases, writes the real %APPDATA%\Hold, and takes the keyboard and the
# screen. <folder> gets the numbered pictures, the settings at each step, Hold's trace and
# results.json. The exit code is 1 if a check failed.

param(
    [Parameter(Mandatory)][string]$From,
    [Parameter(Mandatory)][string]$To,
    [Parameter(Mandatory)][string]$Out
)

$ErrorActionPreference = 'Stop'
if (-not $env:GITHUB_ACTIONS) { throw 'This installs Hold and takes the keyboard: it is meant for a CI runner.' }

New-Item -ItemType Directory -Force $Out | Out-Null
$Out = (Resolve-Path $Out).Path
$Repo = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
$Work = Join-Path $env:RUNNER_TEMP 'hold-update'
$Exe = Join-Path $env:LOCALAPPDATA 'Hold\hold.exe'
# The real folder: the installer starts the new Hold in the person's own environment, where a
# folder given to the old one alone would be lost.
$Data = Join-Path $env:APPDATA 'Hold'
$SettingsFile = Join-Path $Data 'settings.json'
$TraceFile = Join-Path $Data 'trace.log'
$Policy = 'HKLM:\SOFTWARE\Policies\Microsoft\Edge\WebView2\AdditionalBrowserArguments'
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

function Add-Warning([string]$Message) {
    $script:Warnings.Add($Message)
    Write-Host "::warning title=Update::$Message"
}

# -Needed: without it the rest means nothing, the run stops there.
function Step([string]$Name, [scriptblock]$Body, [switch]$Needed) {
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
    if ($failure) { Write-Host "::error title=Update::$Name : $failure" } else { Write-Host "ok   $Name" }
    if ($failure -and $Needed) { throw "stopped after « $Name »" }
}

. (Join-Path $PSScriptRoot 'desktop.ps1')
. (Join-Path $PSScriptRoot 'page.ps1')
. (Join-Path $PSScriptRoot 'fixtures.ps1')
$KeyCodes.D = 0x44
$KeyCodes.H = 0x48

# ---- Hold's process ---------------------------------------------------------------------

function Get-Version { (Get-Item $Exe).VersionInfo.FileVersion }

# Takes the running Hold $Process as the one driven, once it has its window.
function Use-Hold($Process) {
    $script:Hold = $Process
    # (the exit code is only kept for who holds the handle)
    [void]$script:Hold.Handle
    $script:Window = Wait-Until 'Hold has a window' 30 {
        $script:Hold.Refresh()
        if ($script:Hold.HasExited) { throw "Hold ended by itself, exit code $($script:Hold.ExitCode)" }
        ([Desk]::Windows($script:Hold.Id) | Where-Object { $_[1] -and $_[2] -gt 400 -and $_[4] -eq 'Hold' } | Select-Object -First 1)?[0]
    }
    Connect-Page $Port
}

function Start-Hold { Use-Hold (Start-Process $Exe -PassThru) }

function Get-WebViews {
    @(Get-CimInstance Win32_Process -Filter "Name='msedgewebview2.exe'" | Where-Object CommandLine -Match 'dev\.hold\.app')
}

function Close-Hold {
    Send-Keys 'Alt+F4'
    Disconnect-Page
    Assert-That ($script:Hold.WaitForExit(15000)) 'Hold still runs 15 s after Alt F4'
    Assert-That ($script:Hold.ExitCode -eq 0) "Hold's exit code is $($script:Hold.ExitCode)"
    [void](Wait-Until 'no web view of Hold is left' 15 { (Get-WebViews).Count -eq 0 })
}

function Assert-Drawn([string]$Shot) {
    Assert-Front
    Save-Shot $Shot
    $colours = Get-ColourCount
    Assert-That ($colours -gt 30) "the window is blank: $colours colours"
}

function Install-Hold([string]$Installer, [string]$Version) {
    $setup = Start-Process $Installer '/S' -PassThru -Wait
    Assert-That ($setup.ExitCode -eq 0) "the installer's exit code is $($setup.ExitCode)"
    Assert-That (Test-Path $Exe) "$Exe is not there"
    Assert-That ((Get-Version) -eq $Version) "hold.exe is $(Get-Version), $Version expected"
}

function Assert-Registered([string]$Version) {
    $entries = @(Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\*' | Where-Object { $_.PSObject.Properties['DisplayName'] -and $_.DisplayName -eq 'Hold' })
    Assert-That ($entries.Count -eq 1) "$($entries.Count) entries for Hold among Windows' installed apps"
    Assert-That ($entries[0].DisplayVersion -eq $Version) "Windows' installed apps say Hold $($entries[0].DisplayVersion)"
}

# ---- what must be kept --------------------------------------------------------------------

function Save-Settings([string]$Name) { Copy-Item $SettingsFile (Join-Path $Out "settings-$Name.json") }

# The settings of a file, without the window's place, as one text that compares.
function Get-Kept([string]$Name) {
    $s = Get-Content (Join-Path $Out "settings-$Name.json") -Raw -Encoding utf8 | ConvertFrom-Json
    $s | Select-Object version, showHidden, functionBar, letters, commandHistory, favorites, session | ConvertTo-Json -Depth 30 -Compress
}

function Assert-SameSettings([string]$Before, [string]$After) {
    $a = Get-Kept $Before
    $b = Get-Kept $After
    Assert-That ($a -eq $b) "the settings changed:`n$a`n$b"
    $w = $Before, $After | ForEach-Object { (Get-Content (Join-Path $Out "settings-$_.json") -Raw | ConvertFrom-Json).window | ConvertTo-Json -Compress }
    if ($w[0] -ne $w[1]) { Add-Warning "the window's place changed: $($w[0]) then $($w[1])" }
}

# The views show the settings: two panes, their folders, tabs and sort, the hidden file, the
# function bar away, the favourites. $Left is where the left pane must be.
function Assert-Restored([string]$Left) {
    [void](Wait-Until 'both panes are listed' 15 {
            $s = Get-State
            $s.panes.Count -eq 2 -and -not ($s.panes | Where-Object { $_.tab.listing -ne 'ready' })
        })
    $s = Get-State
    Assert-That $s.split 'the second pane is hidden'
    Assert-That ($s.panes[0].tab.path -eq $Left) "the left pane is at $($s.panes[0].tab.path)"
    Assert-That ($s.panes[1].tab.path -eq $F.Right) "the right pane is at $($s.panes[1].tab.path)"
    Assert-That ($s.panes[0].tabs.Count -eq 2 -and $s.panes[0].activeTab -eq 1) "the left pane has $($s.panes[0].tabs.Count) tabs, number $($s.panes[0].activeTab) active"
    Assert-That $s.panes[0].tabs[0].locked 'the first tab is not locked any more'
    Assert-That ($s.panes[1].tab.sort.key -eq 'size' -and $s.panes[1].tab.sort.dir -eq 'desc') 'the right pane lost its sort'
    Assert-That $s.showHidden 'hidden files are not shown any more'
    Assert-That (-not $s.functionBar) 'the function bar came back'
    Assert-That ($s.letters -eq 'quickJump') "letters go to $($s.letters)"
    $names = @($s.favorites | ForEach-Object name)
    Assert-That (($names -join '|') -eq 'Droite|Mes groupes') "the favourites are $($names -join ', ')"
    Assert-That ($s.favorites[1].items[0].name -eq 'Dossier du groupe') 'the group of favourites is empty'
}

function Wait-Listed([string]$Path) {
    [void](Wait-Until "the pane lists $Path" 10 {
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

function Show-Favourites([string]$Shot) {
    Send-Keys 'Ctrl+D'
    [void](Wait-Until 'the favourites menu opens' 5 { (Get-Text '.hold-favorites') -match 'Droite' })
    Save-Shot $Shot
    Send-Keys 'Escape'
    [void](Wait-Until 'the favourites menu closes' 5 { -not (Read-Page "!!document.querySelector('.hold-favorites')") })
}

# Clicks the middle of the element where the page has it, with the mouse.
function Invoke-Click([string]$Selector) {
    $r = Read-Page "(() => { const r = document.querySelector('$Selector').getBoundingClientRect(); return { x: r.x + r.width / 2, y: r.y + r.height / 2, s: devicePixelRatio }; })()"
    Assert-Front
    $o = [Desk]::Client($script:Window)
    [Desk]::Click([int]($o.X + $r.x * $r.s), [int]($o.Y + $r.y * $r.s))
}

# Follows `update` in the state until it is $State; says each change with its time.
function Wait-Update([string]$State, [double]$Seconds) {
    $script:Said = ''
    Wait-Until "the update is « $State »" $Seconds {
        $u = (Get-State).update
        $now = "$($u | ConvertTo-Json -Compress)"
        if ($now -ne $script:Said) {
            $script:Said = $now
            $age = [int]([datetime]::Now - $script:Hold.StartTime).TotalSeconds
            Write-Host "update, $age s after the start: $now"
        }
        Start-Sleep -Milliseconds 400
        if ($u.state -eq $State) { $u }
    }
}

# ======================================================================================

$started = [datetime]::Now
try {
    New-Item -ItemType Directory -Force $Work | Out-Null
    [void][Desk]::SetProcessDpiAwarenessContext([IntPtr]-4)
    [void][Desk]::Resize(1280, 1024)
    Write-Host "screen: $([Desk]::Screen() -join 'x'), Windows $([Environment]::OSVersion.Version)"
    Write-Host "explorer: $(@(Get-Process explorer -ErrorAction Ignore).Count) running"
    # Hold's page answers on a port, for the old Hold and the new one alike; its trace too.
    [void](New-Item -Force $Policy)
    Set-ItemProperty $Policy 'hold.exe' "--remote-debugging-port=$Port"
    [Environment]::SetEnvironmentVariable('HOLD_TRACE', '1', 'User')
    $env:HOLD_TRACE = '1'

    $F = New-Fixtures $Work 'unused'
    $hidden = Join-Path $F.Left 'cache.txt'
    [System.IO.File]::WriteAllText($hidden, 'caché')
    (Get-Item $hidden).Attributes = 'Hidden'
    $Zip = Join-Path $F.Left 'archive.zip'
    $OldSetup = Join-Path $Work "Hold_${From}_x64-setup.exe"

    Step "Hold $From is downloaded from its release and installs silently" -Needed {
        Assert-That (-not (Test-Path $Exe)) 'Hold is already there'
        Invoke-WebRequest "https://github.com/kl-ledge/hold/releases/download/v$From/Hold_${From}_x64-setup.exe" -OutFile $OldSetup
        Install-Hold $OldSetup $From
        Assert-Registered $From
    }

    New-Item -ItemType Directory -Force $Data | Out-Null
    @{
        version = 2; functionBar = $false; letters = 'quickJump'; commandHistory = @('dir', 'echo été')
        favorites = @(
            @{ name = 'Droite'; path = $F.Right }
            @{ name = 'Mes groupes'; items = @(@{ name = 'Dossier du groupe'; path = $F.Originals }) }
        )
        window = @{ x = 10; y = 10; width = 1180; height = 820; maximized = $false }
        session = @{
            split = $true; activePane = 0
            panes = @(
                @{ active = 1; tabs = @(@{ path = (Join-Path $F.Left 'Un dossier'); locked = $true }, @{ path = $F.Left }) }
                @{ active = 0; tabs = @(@{ path = $F.Right; sort = @{ key = 'size'; dir = 'desc' } }) }
            )
        }
    } | ConvertTo-Json -Depth 12 | Set-Content -Encoding utf8NoBOM $SettingsFile

    Step "$From starts, Ctrl H shows the hidden files, it writes its settings as it closes" -Needed {
        Start-Hold
        [void](Wait-Until 'the left pane is listed' 15 { (Get-Tab).listing -eq 'ready' })
        $rows = (Get-Tab).rowCount
        Send-Keys 'Ctrl+H'
        [void](Wait-Until 'the hidden file shows' 5 { (Get-State).showHidden -and (Get-Tab).rowCount -eq $rows + 1 })
        Assert-Restored $F.Left
        Assert-Drawn 'old-first-start'
        Show-Favourites 'old-favourites'
        Close-Hold
        Save-Settings 'old-closed'
    }
    Step "$From starts again and offers nothing yet" -Needed {
        Start-Hold
        Assert-Restored $F.Left
        Assert-That ($script:Hold.MainModule.FileVersionInfo.FileVersion -eq $From) 'another version runs'
        Assert-That ((Get-State).update.state -eq 'idle') "the update is $((Get-State).update.state)"
        Save-Shot 'old-second-start'
    }

    # ---- the update ----
    Step "« Mise à jour prête · $To » comes in the title bar" -Needed {
        # (two minutes, then five more if the first check failed)
        $u = Wait-Update 'ready' 600
        Assert-That ($u.version -eq $To) "the version offered is $($u.version)"
        [void](Wait-Until 'the pill is drawn' 5 { (Get-Text '.hold-update-ready') -match 'Mise à jour prête' })
        Assert-That ((Get-Text '.hold-update-ready').Trim() -eq "Mise à jour prête · $To") "the pill says « $(Get-Text '.hold-update-ready') »"
        Assert-Front
        Save-Shot 'offered'
    }
    Step 'a click: Hold closes, the installer runs, Hold comes back by itself' -Needed {
        $old = $script:Hold
        Invoke-Click '.hold-update-ready'
        $clicked = [datetime]::Now
        Disconnect-Page
        $seen = [System.Collections.Generic.HashSet[string]]::new()
        $copied = $false
        $new = $null
        for ($i = 0; -not $new; $i++) {
            if (([datetime]::Now - $clicked).TotalSeconds -gt 120) { throw "120 s after the click, no new Hold; the old one $($old.HasExited ? 'ended' : 'still runs')" }
            if ($i -lt 25) { Save-Shot 'installing' } else { Start-Sleep -Milliseconds 400 }
            foreach ($p in Get-CimInstance Win32_Process -Filter "Name LIKE '%hold%' OR Name LIKE '%setup%' OR Name LIKE '%installer%'") {
                if ($seen.Add("$($p.ProcessId)")) { Write-Host "$([int]([datetime]::Now - $clicked).TotalSeconds) s: $($p.Name) $($p.ProcessId), parent $($p.ParentProcessId): $($p.CommandLine)" }
            }
            $new = Get-Process hold -ErrorAction Ignore | Where-Object Id -NE $old.Id | Select-Object -First 1
            if ($old.HasExited -and -not $copied) { Save-Settings 'at-click'; $copied = $true }
        }
        Write-Host "the new Hold runs $([int]([datetime]::Now - $clicked).TotalSeconds) s after the click"
        Assert-That ($old.WaitForExit(5000)) 'the old Hold still runs'
        Assert-That ($old.ExitCode -eq 0) "the old Hold's exit code is $($old.ExitCode)"
        Use-Hold $new
        Assert-Drawn 'new-first-start'
    }

    # ---- the new Hold ----
    Step "it is $To, one process, alive after 10 s, its window drawn" {
        Start-Sleep -Seconds 10
        Assert-That (-not $script:Hold.HasExited) 'the new Hold ended by itself'
        Assert-That ((Get-Version) -eq $To) "hold.exe is $(Get-Version)"
        Assert-That ($script:Hold.MainModule.FileVersionInfo.FileVersion -eq $To) 'the process is of another version'
        Assert-That ($script:Hold.Path -eq $Exe) "it runs from $($script:Hold.Path)"
        $all = @(Get-Process hold)
        Assert-That ($all.Count -eq 1) "$($all.Count) hold.exe run"
        Assert-Registered $To
        Assert-Drawn 'new-settled'
    }
    Step 'settings, favourites and session are kept' {
        Assert-Restored $F.Left
        Show-Favourites 'new-favourites'
    }
    Step 'the licence and the notices are beside the program' {
        foreach ($name in 'LICENSE', 'NOTICE', 'THIRD-PARTY-NOTICES.txt') {
            $there = Join-Path (Split-Path $Exe) $name
            Assert-That (Test-Path $there) "$name was not installed"
            Assert-That ((Get-FileHash $there).Hash -eq (Get-FileHash (Join-Path $Repo $name)).Hash) "$name is not the repository's"
        }
    }
    Step 'Ctrl Q draws an image' {
        Set-Cursor 'image.png'
        Send-Keys 'Ctrl+Q'
        [void](Wait-Until 'the image is loaded' 10 {
                Read-Page "[...document.querySelectorAll('.hold-preview .hold-view-image:not(.is-coming)')].some((i) => i.complete && i.naturalWidth === 640)"
            })
        Save-Shot 'new-quick-view'
        for ($i = 0; $i -lt 4; $i++) {
            Assert-Colour '.hold-preview .hold-view-image' (0.15 + 0.7 * ($i % 2)) (0.15 + 0.7 * [math]::Floor($i / 2)) $PngColours[$i] "quarter $($i + 1) of the image"
        }
        Send-Keys 'Ctrl+Q'
        [void](Wait-Until 'the quick view is closed' 5 { -not (Get-State).preview })
    }
    Step 'Enter goes into a zip, Backspace comes out' {
        Set-Cursor 'archive.zip'
        Send-Keys 'Enter'
        Wait-Listed $Zip
        Assert-That ((Get-Tab).rowCount -eq 7) "$((Get-Tab).rowCount) rows, 7 expected"
        Save-Shot 'new-zip'
        Send-Keys 'Back'
        Wait-Listed $F.Left
    }
    Step 'its own check, two minutes after the start, offers nothing more' {
        [void](Wait-Update 'upToDate' 240)
        Assert-That (-not (Read-Page "!!document.querySelector('.hold-update')")) 'a pill is in the title bar'
        Assert-Front
        Save-Shot 'new-up-to-date'
    }
    Step 'closed: the settings it writes are those it was given' {
        Close-Hold
        Save-Settings 'new-closed'
        Assert-SameSettings 'old-closed' 'at-click'
        Assert-SameSettings 'at-click' 'new-closed'
    }
    Step "$To starts again as a person starts it, and closes inside a zip" {
        Start-Hold
        Assert-Restored $F.Left
        Set-Cursor 'archive.zip'
        Send-Keys 'Enter'
        Wait-Listed $Zip
        Close-Hold
        Save-Settings 'new-closed-in-zip'
    }
    Step 'the trace tells the update, and no panic' {
        $trace = @(Get-Content $TraceFile -Encoding utf8)
        $trace | Where-Object { $_ -match '^(update|settings):' } | Out-Host
        foreach ($line in "update: $To ready", "update: installing $To") { Assert-That ($trace -contains $line) "« $line » is not in the trace" }
        Assert-That (-not ($trace -match 'panicked at')) 'Hold panicked'
        $starts = @($trace -match '^trace: start to first rows').Count
        if ($starts -lt 4) { Add-Warning "the trace has $starts starts of the 4: the Hold the installer started does not trace" }
    }

    # ---- a person going back ----
    Copy-Item (Join-Path $Out 'settings-new-closed.json') $SettingsFile
    Step "$From installs over $To" -Needed {
        Get-Process hold -ErrorAction Ignore | Stop-Process -Force
        Install-Hold $OldSetup $From
        Assert-Registered $From
    }
    Step "$From starts with the settings $To left, and reads them" {
        Start-Hold
        Assert-Restored $F.Left
        Assert-Drawn 'back'
        Show-Favourites 'back-favourites'
        Close-Hold
        Save-Settings 'back-closed'
        Assert-SameSettings 'new-closed' 'back-closed'
    }
    Copy-Item (Join-Path $Out 'settings-new-closed-in-zip.json') $SettingsFile
    Step "$From starts with a session $To left inside a zip" {
        Start-Hold
        Start-Sleep -Seconds 5
        $t = (Get-State).panes[0].tab
        Write-Host "the left pane: $($t | Select-Object path, listing, rowCount, alert | ConvertTo-Json -Compress -Depth 5)"
        Assert-Drawn 'back-in-zip'
        Assert-That ((Get-State).panes[1].tab.path -eq $F.Right) 'the right pane is elsewhere'
        # can a person go on from there?
        Send-Keys 'Back'
        Start-Sleep -Seconds 2
        Save-Shot 'back-in-zip-backspace'
        if ((Get-Tab).path -ne $F.Left) { Add-Warning "Backspace leads to $((Get-Tab).path)" }
        Close-Hold
        Save-Settings 'back-in-zip-closed'
    }
}
catch {
    $script:Results.Add([pscustomobject]@{ check = 'the run goes to its end'; passed = $false; failure = "$_ $($_.ScriptStackTrace)"; warnings = @(); shots = @() })
    Write-Host "::error title=Update::$_"
}
finally {
    Disconnect-Page
    Remove-Item -Force $Policy -ErrorAction Ignore
    if (Test-Path $TraceFile) { Copy-Item $TraceFile $Out }
    if (Test-Path $SettingsFile) { Save-Settings 'last' }
    # what Windows says of a program that crashed or hung
    $crashes = @(Get-WinEvent -FilterHashtable @{ LogName = 'Application'; StartTime = $started; Id = 1000, 1001, 1002 } -ErrorAction Ignore | Where-Object Message -Match 'hold')
    $crashes | Format-List TimeCreated, Id, Message | Out-File (Join-Path $Out 'crashes.log')
    if ($crashes) { Write-Host "::warning title=Update::Windows noted $($crashes.Count) crashes, see crashes.log" }
    Get-Process hold -ErrorAction Ignore | Stop-Process -Force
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
