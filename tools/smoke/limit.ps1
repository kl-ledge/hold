# The end of a run that is stuck: it names the check, shows the screen and gives its table, while the
# job still lives (its log and its files are lost when GitHub ends it). Dot-sourced by smoke.ps1.

# What the run does now, for the thread that watches it.
$script:Run = [hashtable]::Synchronized(@{ Check = 'before the first check'; Since = [datetime]::UtcNow; Over = $false })

# results.json, and the table on the screen and in the job's summary.
function Write-Results($Results, [string]$Out) {
    ConvertTo-Json -Depth 5 -InputObject $Results | Set-Content -Encoding utf8NoBOM (Join-Path $Out 'results.json')
    $table = @('| | Check | Pictures |', '|---|---|---|') + @($Results | ForEach-Object {
            "| $($_.passed ? 'ok' : '**FAILED**') | $($_.check)$($_.failure ? " : $($_.failure -replace '\|', '/' -replace '\s+', ' ')" : '')$($_.warnings | ForEach-Object { "<br>warning: $($_ -replace '\|', '/')" }) | $($_.shots -join ', ') |"
        })
    $table | ForEach-Object { [Console]::Out.WriteLine($_) }
    if ($env:GITHUB_STEP_SUMMARY) { $table | Add-Content -Encoding utf8NoBOM $env:GITHUB_STEP_SUMMARY }
}

# After $Minutes, the run ends as a failure, whatever its own thread waits for: a call that never
# returns too. `$script:Run.Over` ends the watch.
function Start-Limit([double]$Minutes, $Results, [string]$Out) {
    Start-ThreadJob -Name 'limit' -ArgumentList $Minutes, $Results, $Out, $script:Run, ${function:Write-Results}.ToString() {
        param($Minutes, $Results, $Out, $Run, $WriteResults)
        $end = [datetime]::UtcNow.AddMinutes($Minutes)
        while ([datetime]::UtcNow -lt $end) {
            if ($Run.Over) { return }
            Start-Sleep -Milliseconds 500
        }
        try {
            $for = [int]([datetime]::UtcNow - $Run.Since).TotalSeconds
            $why = "the run is stopped after $Minutes min; this check has lasted $for s"
            [Console]::Out.WriteLine("::error title=Smoke::$($Run.Check) : $why")
            $stuck = [pscustomobject]@{ check = $Run.Check; passed = $false; failure = $why; warnings = @(); shots = @('stuck.png') }
            & ([scriptblock]::Create($WriteResults)) (@($Results.ToArray()) + $stuck) $Out
            $size = [Desk]::Screen()
            $bitmap = [System.Drawing.Bitmap]::new($size[0], $size[1])
            [System.Drawing.Graphics]::FromImage($bitmap).CopyFromScreen(0, 0, 0, 0, $bitmap.Size)
            $bitmap.Save((Join-Path $Out 'stuck.png'), [System.Drawing.Imaging.ImageFormat]::Png)
            # (each has the step's output open, for which the runner waits)
            $all = @(Get-CimInstance Win32_Process -OperationTimeoutSec 20)
            $all | Where-Object { $_.ParentProcessId -eq $PID -or $_.Name -in 'hold.exe', 'hold-mcp.exe' } |
                ForEach-Object { [Console]::Out.WriteLine("still there: $($_.ProcessId) $($_.CommandLine)"); $_ } |
                Where-Object ParentProcessId -EQ $PID | ForEach-Object { Stop-Process -Force -Id $_.ProcessId -ErrorAction Ignore }
        }
        catch { [Console]::Out.WriteLine("the end of a stuck run: $_") }
        # (an exit would wait for the thread that is stuck)
        finally { [System.Diagnostics.Process]::GetCurrentProcess().Kill() }
    }
}
