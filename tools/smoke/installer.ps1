# The installer over a Hold that agents use, then the uninstaller. Dot-sourced by smoke.ps1.

# Runs the installer or the uninstaller, and gives its exit code. One that asks something never
# ends: a picture, then a failure.
function Invoke-Setup([string]$Program, [string]$Arguments) {
    $setup = Start-Process $Program $Arguments -PassThru
    [void]$setup.Handle
    if (-not $setup.WaitForExit(120000)) {
        Save-Shot 'setup-stuck'
        $setup.Kill()
        [void]$setup.WaitForExit(5000)
        throw "$(Split-Path -Leaf $Program) $Arguments still runs after 120 s"
    }
    $setup.ExitCode
}

# A client that starts hold-mcp.exe again as soon as it ends, and has it call Hold five times a
# second, until the file $Stop is there. The job gives how many times it started it. Nothing it does
# waits for ever: a hold-mcp.exe that no longer reads is ended, and the job fails.
function Start-StubbornClient([string]$Program, [string]$Stop) {
    Start-ThreadJob -ArgumentList $Program, $Stop {
        param($Program, $Stop)
        $start = [System.Diagnostics.ProcessStartInfo]::new($Program)
        $start.UseShellExecute = $false
        $start.CreateNoWindow = $true
        # (kept open: hold-mcp.exe ends with its stdin)
        $start.RedirectStandardInput = $true
        $start.RedirectStandardOutput = $true
        $hello = '{"jsonrpc":"2.0","id":0,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"client obstiné","version":"1"}}}'
        $start.StandardInputEncoding = [System.Text.UTF8Encoding]::new($false)
        $starts = 0
        $turn = 0
        $running = $null
        $deaf = 0
        $say = {
            param($Line)
            if (-not $running.StandardInput.WriteLineAsync($Line).Wait(5000)) {
                Set-Variable deaf ($deaf + 1) -Scope 1
                $running.Kill()
            }
        }
        while (-not (Test-Path $Stop)) {
            try {
                if (-not $running -or $running.HasExited) {
                    $running = $null
                    $running = [System.Diagnostics.Process]::Start($start)
                    $starts++
                    # (read, and dropped)
                    $running.BeginOutputReadLine()
                    & $say $hello
                    & $say '{"jsonrpc":"2.0","method":"notifications/initialized"}'
                }
                if (++$turn % 10 -eq 0) {
                    & $say ('{"jsonrpc":"2.0","id":' + $turn + ',"method":"tools/call","params":{"name":"status","arguments":{}}}')
                }
            }
            # (it is being replaced, or was just ended)
            catch { Write-Verbose "$_" }
            Start-Sleep -Milliseconds 20
        }
        # (with a time: without one, it also waits for whoever else has its output open)
        if ($running -and -not $running.HasExited) { $running.Kill(); [void]$running.WaitForExit(5000) }
        if ($deaf) { throw "hold-mcp.exe did not read its input for 5 s, $deaf times" }
        $starts
    }
}

# Ends the client, and gives how many times it started hold-mcp.exe.
function Stop-StubbornClient($Client, [string]$Stop) {
    Set-Content $Stop ''
    if (-not (Wait-Job $Client -Timeout 30)) {
        Save-Shot 'client-stuck'
        throw "the client of hold-mcp.exe still runs 30 s after it was told to end"
    }
    Receive-Job $Client -AutoRemoveJob -Wait
}

# Adds a few bytes at the end of a program, which still runs: an older version, for the checks.
function Set-Older([string]$Program) {
    [void](Wait-Until "$Program can be written" 10 {
            try { [System.IO.File]::AppendAllText($Program, 'older'); $true } catch { $false }
        })
}

# The files of the Hold in $Folder, each with its hash.
function Get-Installed([string]$Folder) {
    (Get-ChildItem -File $Folder | Sort-Object Name | ForEach-Object { "$($_.Name) $((Get-FileHash $_.FullName).Hash)" }) -join "`n"
}

# A PowerShell in a console of its own that has $File open, as one that reads it has: nobody writes the
# file meanwhile. It lets go after $Seconds, then goes on living.
function Start-Reader([string]$File, [double]$Seconds, [string]$Work) {
    $ready = Join-Path $Work "reader-$([guid]::NewGuid())"
    $text = @"
`$held = [System.IO.File]::Open('$File', 'Open', 'Read', 'Read')
[System.IO.File]::WriteAllText('$ready', '')
Start-Sleep -Milliseconds $([int]($Seconds * 1000))
`$held.Dispose()
Start-Sleep -Seconds 600
"@
    $encoded = [Convert]::ToBase64String([System.Text.Encoding]::Unicode.GetBytes($text))
    # (its own console: what ends it by Ctrl C must not reach the job's)
    $reader = Start-Process powershell.exe "-NoProfile -EncodedCommand $encoded" -WindowStyle Minimized -PassThru
    [void]$reader.Handle
    [void](Wait-Until 'the other program has the file open' 30 { Test-Path $ready })
    $reader
}

# How long another program keeps hold.exe, in seconds: still when a slow installer first looks, and less than
# the 10 s it then waits (HOLD_CLOSE, installer/hooks.nsh).
$HeldFor = 8

# $Mcp and $Exe: those installed. Hold is closed at the start, and uninstalled at the end.
function Test-Installer([string]$Installer, [string]$Mcp, [string]$Exe, [string]$Work) {
    $folder = Split-Path $Exe
    $licence = Join-Path $folder 'LICENSE'
    $environment = @{ APPDATA = (Join-Path $Work 'appdata-agent') }
    $new = Get-Installed $folder
    $hashes = @{}
    foreach ($file in $Mcp, $Exe, $licence) { $hashes[$file] = (Get-FileHash $file).Hash }

    # No Hold, no agent, and files of an older version, whatever the check before did.
    $older = {
        try { Stop-Agent } catch { Write-Host "the agent: $_" }
        Get-Process hold, hold-mcp -ErrorAction Ignore | Stop-Process -Force
        [void](Wait-Until 'no Hold is left' 10 { -not (Get-Process hold, hold-mcp -ErrorAction Ignore) })
        foreach ($file in $hashes.Keys) { if ((Get-FileHash $file).Hash -eq $hashes[$file]) { Set-Older $file } }
    }
    $windowShows = {
        $window = Get-HoldWindow
        $window -and [Desk]::IsWindowVisible($window)
    }

    Step 'hold-mcp.exe held by another program: the installer gives up, the old Hold is whole' {
        . $older
        $old = Get-Installed $folder
        # (read alone is shared: the file can neither be written nor renamed)
        $held = [System.IO.File]::Open($Mcp, 'Open', 'Read', 'Read')
        try { $code = Invoke-Setup $Installer '/S' } finally { $held.Dispose() }
        Assert-That ($code -eq 2) "the installer's exit code is $code, not 2"
        Assert-That ((Get-Installed $folder) -eq $old) 'a file changed'
    }
    Step 'LICENSE held by another program: the same; let go, it installs' {
        . $older
        $old = Get-Installed $folder
        $held = [System.IO.File]::Open($licence, 'Open', 'Read', 'Read')
        try { $code = Invoke-Setup $Installer '/S' } finally { $held.Dispose() }
        Assert-That ($code -eq 2) "the installer's exit code is $code, not 2"
        Assert-That ((Get-Installed $folder) -eq $old) 'a file changed'
        $code = Invoke-Setup $Installer '/S'
        Assert-That ($code -eq 0) "once let go, the installer's exit code is $code"
        Assert-That ((Get-Installed $folder) -eq $new) 'the files are not all the new ones'
    }
    Step 'hold.exe cannot be written: hold-mcp.exe gets its name back, the old Hold opens again' {
        . $older
        $old = Get-Installed $folder
        Start-Agent $Mcp 'agent de mise à jour' $environment
        # (refused by its rights: no program holds it)
        $me = [System.Security.Principal.WindowsIdentity]::GetCurrent().User.Value
        icacls $Exe /deny "*${me}:(WD)" | Out-Null
        Assert-That ($LASTEXITCODE -eq 0) 'icacls did not refuse the writing'
        try { $code = Invoke-Setup $Installer '/S /UPDATE /R' }
        finally { icacls $Exe /remove:d "*$me" | Out-Null }
        Assert-That ($code -eq 2) "the installer's exit code is $code, not 2"
        # (ended once hold-mcp.exe was put aside: the installer went that far)
        Assert-That ($script:Agent.HasExited) 'the installer gave up before it put hold-mcp.exe aside'
        Assert-That ((Get-Installed $folder) -eq $old) 'a file changed'
        [void](Wait-Until 'the old Hold shows its window' 30 $windowShows)
    }
    Step 'updated while an agent is connected and a client starts hold-mcp.exe again and calls: all is replaced' {
        . $older
        Start-Agent $Mcp 'agent de mise à jour' $environment
        [void](Invoke-AgentTool 'status')
        $old = Get-Process hold
        $stop = Join-Path $Work 'stop-client'
        $client = Start-StubbornClient $Mcp $stop
        try {
            [void](Wait-Until 'the client has its own hold-mcp.exe' 10 { @(Get-Process hold-mcp -ErrorAction Ignore).Count -ge 2 })
            # (as the updater runs it, tauri-plugin-updater's updater_parameters)
            $code = Invoke-Setup $Installer '/P /UPDATE /R /ARGS'
            Assert-That ($code -eq 0) "the installer's exit code is $code"
            [void](Wait-Until 'the client has the new hold-mcp.exe' 10 { Get-Process hold-mcp -ErrorAction Ignore })
        }
        finally {
            # (said after what failed above, if something did)
            $stuck = $null
            try { $starts = Stop-StubbornClient $client $stop } catch { $stuck = "$_" }
        }
        Assert-That (-not $stuck) $stuck
        Write-Host "the client started hold-mcp.exe $starts times"
        Assert-That ($starts -ge 2) 'the installer did not end the hold-mcp.exe of the client'
        Assert-That ($script:Agent.HasExited) 'the hold-mcp.exe of the agent still runs'
        Assert-That ($old.HasExited) 'the old Hold still runs'
        Assert-That ((Get-Installed $folder) -eq $new) 'the files are not all the new ones'
        [void](Wait-Until 'the new Hold shows its window' 30 $windowShows)
        Save-Shot 'updated'
    }
    Step 'a Hold started for an agent, updated with /R alone: it comes back with its window' {
        . $older
        Start-Agent $Mcp 'agent de mise à jour' $environment
        [void](Invoke-AgentTool 'status')
        Assert-That (-not (& $windowShows)) "Hold's window shows before the update"
        # (what update.rs asks for in that case)
        $code = Invoke-Setup $Installer '/P /UPDATE /R'
        Assert-That ($code -eq 0) "the installer's exit code is $code"
        Assert-That ((Get-Installed $folder) -eq $new) 'the files are not all the new ones'
        [void](Wait-Until 'the new Hold shows its window' 30 $windowShows)
    }
    Step 'updated while other programs have hold.exe open, or its name: they live, Hold is replaced' {
        . $older
        [void](Start-Process $Exe -PassThru)
        [void](Wait-Until 'Hold shows its window' 30 $windowShows)
        $old = Get-Process hold
        $elsewhere = Join-Path $Work 'ailleurs'
        New-Item -ItemType Directory -Force $elsewhere | Out-Null
        Copy-Item "$env:SystemRoot\System32\cmd.exe" (Join-Path $elsewhere 'hold.exe')
        $other = Start-Process (Join-Path $elsewhere 'hold.exe') '/k' -WindowStyle Minimized -PassThru
        [void]$other.Handle
        $reader = $null
        try {
            $reader = Start-Reader $Exe $HeldFor $Work
            $code = Invoke-Setup $Installer '/P /UPDATE /R'
            Assert-That (-not $reader.HasExited) 'the installer ended the program that had hold.exe open'
            Assert-That (-not $other.HasExited) 'the installer ended a hold.exe of another folder'
        }
        finally { $reader, $other | Where-Object { $_ -and -not $_.HasExited } | Stop-Process -Force }
        Assert-That ($code -eq 0) "the installer's exit code is $code"
        Assert-That ($old.HasExited) 'the old Hold still runs'
        Assert-That ((Get-Installed $folder) -eq $new) 'the files are not all the new ones'
        [void](Wait-Until 'the new Hold shows its window' 30 $windowShows)
    }
    Step 'hold.exe kept by another program: the installer gives up, it lives, the old Hold opens again' {
        . $older
        $old = Get-Installed $folder
        [void](Start-Process $Exe -PassThru)
        [void](Wait-Until 'Hold shows its window' 30 $windowShows)
        $reader = Start-Reader $Exe 300 $Work
        try {
            $code = Invoke-Setup $Installer '/S /UPDATE /R'
            Assert-That (-not $reader.HasExited) 'the installer ended the program that had hold.exe open'
        }
        finally { if (-not $reader.HasExited) { Stop-Process -Force -Id $reader.Id } }
        Assert-That ($code -eq 2) "the installer's exit code is $code, not 2"
        Assert-That ((Get-Installed $folder) -eq $old) 'a file changed'
        [void](Wait-Until 'the old Hold shows its window' 30 $windowShows)
    }
    try { Stop-Agent } catch { Write-Host "the agent: $_" }
    Step 'the agent connects again, to the new Hold' {
        Start-Agent $Mcp 'agent de mise à jour' $environment
        Assert-That ((Invoke-AgentTool 'status').panes.Count -ge 1) 'status gives no pane'
        # (a hold.exe the agent starts while Hold runs hands over and ends, as a second launch: it
        # can still be listed a moment)
        Assert-OneHold
    }
    Step 'uninstalled while an agent is connected and another program has hold.exe open: nothing is left, it lives' {
        $reader = Start-Reader $Exe $HeldFor $Work
        try {
            # (it runs from a copy of itself, and the first process ends at once)
            [void](Invoke-Setup (Join-Path $folder 'uninstall.exe') '/S')
            [void](Wait-Until "$folder is gone" 60 { -not (Test-Path $folder) })
            Assert-That (-not $reader.HasExited) 'the uninstaller ended the program that had hold.exe open'
        }
        finally { if (-not $reader.HasExited) { Stop-Process -Force -Id $reader.Id } }
        Assert-That (-not (Get-Process hold, hold-mcp -ErrorAction Ignore)) 'a hold.exe or a hold-mcp.exe still runs'
    }
}
