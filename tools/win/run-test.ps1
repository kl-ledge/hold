# Copyright (c) 2026 kl-ledge. MIT License: see LICENSE.
#
# Runs one test program for `hold-build cargo test` (cargo's `runner`) and gives its exit code, but for one crash that is
# not Hold's: AMD's graphics driver, which Windows' PDF reader loads, can fail while a program that drew a PDF exits, its
# tests all over. That exit is taken for a success, and said, only when all three hold:
#   - the last line written is a summary where no test failed, of as many tests as the program said it runs (a program it
#     started may write a summary too);
#   - its code is 0xC0000005;
#   - Windows' log names atidxx64.dll for this very process (its number and the time it started).
# Any other crash, in that driver before the summary too, stays a failure. CI does not use this file.
$ErrorActionPreference = 'Stop'
# (not $args: PowerShell cuts --skip=a::b in two)
$line = [Environment]::GetCommandLineArgs()
$own = @($line | Select-Object -Skip ([array]::IndexOf($line, '-File') + 2))
$program = $own[0]
$driver = 'atidxx64.dll'
$utf8 = [System.Text.UTF8Encoding]::new($false)
[Console]::OutputEncoding = $utf8

# (the log's numbers are texts in base 16 on older Windows)
function Get-Number($value) { if ($value -is [string]) { [Convert]::ToInt64($value, 16) } else { [long]$value } }

# (quoted as Windows' programs read their command line)
$quoted = @($own | Select-Object -Skip 1 | ForEach-Object { '"' + ($_ -replace '(\\*)"', '$1$1\"' -replace '(\\+)$', '$1$1') + '"' })
$start = [System.Diagnostics.ProcessStartInfo]::new($program, $quoted -join ' ')
$start.UseShellExecute = $false
$start.RedirectStandardOutput = $true
$start.StandardOutputEncoding = $utf8
$start.WorkingDirectory = (Get-Location).ProviderPath
$process = [System.Diagnostics.Process]::Start($start)
$started = $process.StartTime.ToFileTimeUtc()
$last = ''
$tests = $null
while ($null -ne ($line = $process.StandardOutput.ReadLine())) {
    [Console]::Out.WriteLine($line)
    if ($line.Trim()) { $last = $line }
    if ($null -eq $tests -and $line -cmatch '^running (\d+) tests?$') { $tests = [int]$Matches[1] }
}
$process.WaitForExit()
$code = $process.ExitCode

$whole = $last -cmatch '^test result: ok\. (\d+) passed; 0 failed; (\d+) ignored; (\d+) measured; ' -and
    [int]$Matches[1] + [int]$Matches[2] + [int]$Matches[3] -eq $tests
if ($code -eq 0xC0000005 -and $whole) {
    # (Windows writes its log a moment after the end)
    $wait = [System.Diagnostics.Stopwatch]::StartNew()
    do {
        $named = Get-WinEvent -ErrorAction SilentlyContinue -FilterHashtable @{
            LogName = 'Application'; ProviderName = 'Application Error'; Id = 1000; StartTime = $process.StartTime
        } | Where-Object {
            $p = $_.Properties
            (Get-Number $p[8].Value) -eq $process.Id -and (Get-Number $p[9].Value) -eq $started
        } | Select-Object -First 1
        if (-not $named) { Start-Sleep -Milliseconds 500 }
    } while (-not $named -and $wait.Elapsed.TotalSeconds -lt 20)
    $module = if ($named) { "$($named.Properties[3].Value)" } else { 'nothing' }
    if ($module -eq $driver) {
        [Console]::Error.WriteLine("run-test: every test passed, then $driver $($named.Properties[4].Value) (AMD's driver) crashed as the program exited: taken for a success")
        exit 0
    }
    [Console]::Error.WriteLine("run-test: every test passed, then the program crashed as it exited; Windows' log names $module, not ${driver}: a failure")
}
exit $code
