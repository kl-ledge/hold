# The installer over a Hold that agents use, then the uninstaller. Dot-sourced by smoke.ps1.

# Runs the installer or the uninstaller, and gives its exit code. One that asks something never
# ends: a picture, then a failure.
function Invoke-Setup([string]$Program, [string]$Arguments) {
    $setup = Start-Process $Program $Arguments -PassThru
    [void]$setup.Handle
    if (-not $setup.WaitForExit(120000)) {
        Save-Shot 'setup-stuck'
        $setup.Kill()
        throw "$(Split-Path -Leaf $Program) $Arguments still runs after 120 s"
    }
    $setup.ExitCode
}

# A client that starts hold-mcp.exe again as soon as it ends, until the file $Stop is there. The job
# gives how many times it started it.
function Start-StubbornClient([string]$Program, [string]$Stop) {
    Start-ThreadJob -ArgumentList $Program, $Stop {
        param($Program, $Stop)
        $start = [System.Diagnostics.ProcessStartInfo]::new($Program)
        $start.UseShellExecute = $false
        $start.CreateNoWindow = $true
        # (kept open: hold-mcp.exe ends with its stdin)
        $start.RedirectStandardInput = $true
        $starts = 0
        $running = $null
        while (-not (Test-Path $Stop)) {
            if (-not $running -or $running.HasExited) {
                try {
                    $running = [System.Diagnostics.Process]::Start($start)
                    $starts++
                }
                # (it is being replaced)
                catch { $running = $null }
            }
            Start-Sleep -Milliseconds 20
        }
        if ($running -and -not $running.HasExited) { $running.Kill(); $running.WaitForExit() }
        $starts
    }
}

# Adds a few bytes at the end of a program, which still runs: an older version, for the checks.
function Set-Older([string]$Program) {
    [void](Wait-Until "$Program can be written" 10 {
            try { [System.IO.File]::AppendAllText($Program, 'older'); $true } catch { $false }
        })
}

function Assert-NothingAside([string]$Folder) {
    $aside = @(Get-ChildItem $Folder -Filter 'hold-mcp.exe.old*' -ErrorAction Ignore)
    Assert-That ($aside.Count -eq 0) "left in ${Folder}: $($aside.Name -join ', ')"
}

# $Mcp and $Exe: those installed. Hold is closed at the start, and uninstalled at the end.
function Test-Installer([string]$Installer, [string]$Mcp, [string]$Exe, [string]$Work) {
    $folder = Split-Path $Exe
    $environment = @{ APPDATA = (Join-Path $Work 'appdata-agent') }
    $newMcp = (Get-FileHash $Mcp).Hash
    $newExe = (Get-FileHash $Exe).Hash

    Step 'hold-mcp.exe held by another program: the installer gives up, the old Hold is whole' {
        Set-Older $Mcp
        Set-Older $Exe
        $oldMcp = (Get-FileHash $Mcp).Hash
        $oldExe = (Get-FileHash $Exe).Hash
        # (read alone is shared: the file can neither be written nor renamed)
        $held = [System.IO.File]::Open($Mcp, 'Open', 'Read', 'Read')
        try { $code = Invoke-Setup $Installer '/S' } finally { $held.Dispose() }
        Assert-That ($code -eq 2) "the installer's exit code is $code, not 2"
        Assert-That ((Get-FileHash $Mcp).Hash -eq $oldMcp) 'hold-mcp.exe changed'
        Assert-That ((Get-FileHash $Exe).Hash -eq $oldExe) 'hold.exe changed'
        Assert-NothingAside $folder
    }
    Step 'updated while an agent is connected and a client starts hold-mcp.exe again: both are replaced' {
        Assert-That ((Get-FileHash $Mcp).Hash -ne $newMcp) 'the older hold-mcp.exe is not in place'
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
            Set-Content $stop ''
            $starts = Receive-Job $client -Wait -AutoRemoveJob
        }
        Write-Host "the client started hold-mcp.exe $starts times"
        Assert-That ($starts -ge 2) 'the installer did not end the hold-mcp.exe of the client'
        Assert-That ($script:Agent.HasExited) 'the hold-mcp.exe of the agent still runs'
        Assert-That ($old.HasExited) 'the old Hold still runs'
        Assert-That ((Get-FileHash $Mcp).Hash -eq $newMcp) 'hold-mcp.exe was not replaced'
        Assert-That ((Get-FileHash $Exe).Hash -eq $newExe) 'hold.exe was not replaced'
        Assert-NothingAside $folder
        [void](Wait-Until 'the new Hold shows its window' 30 {
                $window = Get-HoldWindow
                $window -and [Desk]::IsWindowVisible($window)
            })
        Save-Shot 'updated'
    }
    try { Stop-Agent } catch { Write-Host "the agent: $_" }
    Step 'the agent connects again, to the new Hold' {
        Start-Agent $Mcp 'agent de mise à jour' $environment
        Assert-That ((Invoke-AgentTool 'status').panes.Count -ge 1) 'status gives no pane'
        Assert-That (@(Get-Process hold).Count -eq 1) 'there is not one hold.exe'
    }
    Step 'uninstalled while an agent is connected: nothing is left' {
        # (it runs from a copy of itself, and the first process ends at once)
        [void](Invoke-Setup (Join-Path $folder 'uninstall.exe') '/S')
        [void](Wait-Until "$folder is gone" 60 { -not (Test-Path $folder) })
        Assert-That (-not (Get-Process hold, hold-mcp -ErrorAction Ignore)) 'a hold.exe or a hold-mcp.exe still runs'
    }
}
