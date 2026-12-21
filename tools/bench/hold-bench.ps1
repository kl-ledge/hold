<#
.SYNOPSIS
    Creates the folder of Hold's bench: %TEMP%\hold-bench\100k, 100 000 empty files whose
    names vary (numbers for the natural sort, accents, several extensions, none) and 500
    folders.

.DESCRIPTION
    Idempotent: a file or folder already there is left alone, so a second run only fills in
    what is missing, and a full folder is seen at once. -Clean deletes the whole bench folder.
    See docs/recette/README.md for the bench's rules.

.EXAMPLE
    powershell -ExecutionPolicy Bypass -File tools\bench\hold-bench.ps1
    powershell -ExecutionPolicy Bypass -File tools\bench\hold-bench.ps1 -Clean
#>
[CmdletBinding()]
param(
    [switch]$Clean
)

$ErrorActionPreference = 'Stop'
$root = Join-Path $env:TEMP 'hold-bench'
$dir = Join-Path $root '100k'
$files = 100000
$folders = 500

if ($Clean) {
    if (Test-Path -LiteralPath $root) {
        Remove-Item -LiteralPath $root -Recurse -Force
        Write-Host "Deleted $root"
    } else {
        Write-Host "Nothing to delete: $root does not exist"
    }
    return
}

# The name of file $i: eight patterns, so that the sort meets numbers (2 before 10),
# accents, upper and lower case, several extensions and none.
function Get-BenchName([int]$i) {
    switch ($i % 8) {
        0 { 'IMG_{0:D5}.jpg' -f $i }
        1 { "rapport $i.pdf" }
        2 { "Facture-$i.xlsx" }
        3 { "note $i.txt" }
        # (written with [char] codes: Windows PowerShell reads a script without a BOM as ANSI)
        4 { "$([char]0xC9)t$([char]0xE9) $i.md" }
        5 { "archive $i.7z" }
        6 { "photo ($i).png" }
        7 { "LISEZMOI$i" }
    }
}

[System.IO.Directory]::CreateDirectory($dir) | Out-Null

$have = [System.IO.Directory]::EnumerateFileSystemEntries($dir) | Measure-Object | Select-Object -ExpandProperty Count
if ($have -eq $files + $folders) {
    Write-Host "Ready: $dir ($files files, $folders folders)"
    return
}

$watch = [System.Diagnostics.Stopwatch]::StartNew()
$made = 0
for ($i = 1; $i -le $folders; $i++) {
    $path = Join-Path $dir ("Dossier $i")
    if (-not [System.IO.Directory]::Exists($path)) {
        [System.IO.Directory]::CreateDirectory($path) | Out-Null
        $made++
    }
}
for ($i = 1; $i -le $files; $i++) {
    $path = Join-Path $dir (Get-BenchName $i)
    if (-not [System.IO.File]::Exists($path)) {
        [System.IO.File]::Create($path).Dispose()
        $made++
    }
    if ($i % 10000 -eq 0) {
        Write-Progress -Activity 'hold-bench' -Status "$i / $files" -PercentComplete ($i * 100 / $files)
    }
}
Write-Progress -Activity 'hold-bench' -Completed
Write-Host ("Ready: $dir ($files files, $folders folders; $made made in {0:N1} s)" -f $watch.Elapsed.TotalSeconds)
