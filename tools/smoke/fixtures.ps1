# The files the smoke run works on, all made here: nothing is downloaded. Dot-sourced by
# smoke.ps1. Each picture has flat colours at known places, so that a screenshot can tell a
# picture that is drawn from a blank frame.

Add-Type -AssemblyName System.Drawing
Add-Type -AssemblyName System.IO.Compression
Add-Type -AssemblyName System.IO.Compression.FileSystem

# The four quarters of each picture: top left, top right, bottom left, bottom right.
$PngColours = @(@(208, 32, 32), @(32, 160, 64), @(32, 64, 208), @(224, 192, 32))
$JpegColours = @(@(32, 160, 176), @(224, 112, 32), @(128, 48, 160), @(96, 176, 48))
# The band at the top of each PDF page, and the stripe down its left edge.
$PdfColours = @(@(204, 51, 51), @(51, 153, 51), @(51, 51, 204))

function New-Picture([string]$Path, $Colours, [string]$Words, $Format) {
    $bitmap = [System.Drawing.Bitmap]::new(640, 400)
    $canvas = [System.Drawing.Graphics]::FromImage($bitmap)
    try {
        for ($i = 0; $i -lt 4; $i++) {
            $c = $Colours[$i]
            $brush = [System.Drawing.SolidBrush]::new([System.Drawing.Color]::FromArgb($c[0], $c[1], $c[2]))
            $canvas.FillRectangle($brush, ($i % 2) * 320, [math]::Floor($i / 2) * 200, 320, 200)
            $brush.Dispose()
        }
        $font = [System.Drawing.Font]::new('Segoe UI', 28)
        $middle = [System.Drawing.StringFormat]::new()
        $middle.Alignment = 'Center'
        $middle.LineAlignment = 'Center'
        $canvas.DrawString($Words, $font, [System.Drawing.Brushes]::White, [System.Drawing.RectangleF]::new(0, 0, 640, 400), $middle)
        $bitmap.Save($Path, $Format)
    }
    finally {
        $canvas.Dispose()
        $bitmap.Dispose()
    }
}

# A PDF of three A4 pages, each with a band and a stripe of its own colour, and its number.
function New-Pdf([string]$Path) {
    $count = $PdfColours.Count
    $objects = [System.Collections.Generic.List[string]]::new()
    $kids = (0..($count - 1) | ForEach-Object { "$(4 + 2 * $_) 0 R" }) -join ' '
    $objects.Add('<< /Type /Catalog /Pages 2 0 R >>')
    $objects.Add("<< /Type /Pages /Kids [$kids] /Count $count >>")
    $objects.Add('<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>')
    for ($i = 0; $i -lt $count; $i++) {
        $c = $PdfColours[$i] | ForEach-Object { ($_ / 255).ToString('0.###', [cultureinfo]::InvariantCulture) }
        $draw = "$($c -join ' ') rg 50 642 495 150 re 20 40 15 762 re f 0 0 0 rg BT /F1 36 Tf 60 560 Td (Hold, page $($i + 1) sur $count) Tj ET"
        $objects.Add("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Resources << /Font << /F1 3 0 R >> >> /Contents $(5 + 2 * $i) 0 R >>")
        $objects.Add("<< /Length $($draw.Length) >>`nstream`n$draw`nendstream")
    }
    $text = [System.Text.StringBuilder]::new("%PDF-1.4`n")
    $offsets = @()
    for ($i = 0; $i -lt $objects.Count; $i++) {
        $offsets += $text.Length
        [void]$text.Append("$($i + 1) 0 obj`n$($objects[$i])`nendobj`n")
    }
    $xref = $text.Length
    [void]$text.Append("xref`n0 $($objects.Count + 1)`n0000000000 65535 f `n")
    foreach ($at in $offsets) { [void]$text.Append(('{0:D10} 00000 n ' -f $at) + "`n") }
    [void]$text.Append("trailer`n<< /Size $($objects.Count + 1) /Root 1 0 R >>`nstartxref`n$xref`n%%EOF`n")
    [System.IO.File]::WriteAllText($Path, $text.ToString(), [System.Text.Encoding]::ASCII)
}

# A Word document of one sentence: the three parts Word asks for.
function New-Docx([string]$Path) {
    $parts = [ordered]@{
        '[Content_Types].xml' = '<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>'
        '_rels/.rels'         = '<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="r1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>'
        'word/document.xml'   = '<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:r><w:t>Une lettre.</w:t></w:r></w:p></w:body></w:document>'
    }
    $zip = [System.IO.Compression.ZipFile]::Open($Path, 'Create')
    try {
        foreach ($name in $parts.Keys) {
            $out = [System.IO.StreamWriter]::new($zip.CreateEntry($name).Open())
            $out.Write($parts[$name])
            $out.Dispose()
        }
    }
    finally { $zip.Dispose() }
}

# A program that writes $Marker when it runs: the only proof that something started it.
function New-Program([string]$Path, [string]$Marker) {
    $csc = Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319\csc.exe'
    $source = "$Path.cs"
    "class P { static void Main() { System.IO.File.WriteAllText(@`"$Marker`", `"started`"); } }" | Set-Content $source
    & $csc /nologo "/out:$Path" $source | Out-Host
    Remove-Item $source
    # it must be able to say so, or its silence proves nothing
    & $Path | Out-Host
    if (-not (Test-Path $Marker)) { throw "the test program does not write its marker" }
    Remove-Item $Marker
}

function Invoke-SevenZip {
    & 7z @args | Out-File -Append (Join-Path $Out 'fixtures.log')
    if ($LASTEXITCODE -ne 0) { throw "7z $($args[0]) failed: $LASTEXITCODE" }
}

# Makes everything under $Work and returns where it is. `left` and `right` are the two panes'
# folders, `originals` what the archives were made from.
function New-Fixtures([string]$Work, [string]$Password) {
    $f = [ordered]@{
        Left      = Join-Path $Work 'gauche'
        Right     = Join-Path $Work 'droite'
        Originals = Join-Path $Work 'originaux'
        Marker    = Join-Path $Work 'started.txt'
    }
    $deep = Join-Path $f.Originals 'sous-dossier\profond'
    New-Item -ItemType Directory -Force $f.Left, $f.Right, $deep, (Join-Path $f.Left 'Un dossier') | Out-Null

    $lines = @('Première ligne du fichier texte.', 'Accents : é è à ç ù œ € « guillemets ».') + (3..60 | ForEach-Object { "Ligne $_" })
    $text = $lines -join "`r`n"
    [System.IO.File]::WriteAllText((Join-Path $f.Left 'texte.txt'), $text)
    New-Picture (Join-Path $f.Left 'image.png') $PngColours 'Hold PNG' ([System.Drawing.Imaging.ImageFormat]::Png)
    New-Picture (Join-Path $f.Left 'photo.jpg') $JpegColours 'Hold JPEG' ([System.Drawing.Imaging.ImageFormat]::Jpeg)
    New-Pdf (Join-Path $f.Left 'pages.pdf')
    New-Docx (Join-Path $f.Left 'lettre.docx')
    [System.IO.File]::WriteAllText((Join-Path $f.Left 'Un dossier\dedans.txt'), 'dedans')
    New-Item -ItemType Directory (Join-Path $f.Left 'Un dossier\été') | Out-Null
    [System.IO.File]::WriteAllText((Join-Path $f.Left 'Un dossier\été\août.txt'), $text)
    # (the right pane gets another file of this name when the conflicts are tried)
    [System.IO.File]::WriteAllText((Join-Path $f.Left 'conflit.txt'), 'nouveau')
    [System.IO.File]::WriteAllText((Join-Path $f.Left 'seul.txt'), 'seul')
    [System.IO.File]::WriteAllText((Join-Path $f.Right 'repère.txt'), 'repère')

    foreach ($name in 'texte.txt', 'image.png', 'photo.jpg', 'pages.pdf') {
        Copy-Item (Join-Path $f.Left $name) $f.Originals
    }
    New-Program (Join-Path $f.Originals 'programme.exe') $f.Marker
    [System.IO.File]::WriteAllText((Join-Path $f.Originals 'sous-dossier\notes été.txt'), 'Notes prises en été.')
    $bytes = [byte[]]::new(300000)
    [System.Random]::new(4).NextBytes($bytes)
    [System.IO.File]::WriteAllBytes((Join-Path $deep 'données.bin'), $bytes)

    [System.IO.Compression.ZipFile]::CreateFromDirectory($f.Originals, (Join-Path $f.Left 'archive.zip'))
    # the same files in one folder at the root
    [System.IO.Compression.ZipFile]::CreateFromDirectory($f.Originals, (Join-Path $f.Left 'une-racine.zip'), 'Optimal', $true)
    Push-Location $f.Originals
    try {
        Invoke-SevenZip a (Join-Path $f.Left 'autre.7z') '.'
        # -mhe=on: the names are encrypted too, so that entering asks for the password
        Invoke-SevenZip a "-p$Password" '-mhe=on' (Join-Path $f.Left 'secret.7z') '.'
        # stored, so that a byte of texte.txt can be found and changed
        $damaged = Join-Path $f.Left 'abimee.zip'
        Invoke-SevenZip a '-tzip' '-mx=0' $damaged '.'
    }
    finally { Pop-Location }
    $bytes = [System.IO.File]::ReadAllBytes($damaged)
    $at = [System.Text.Encoding]::Latin1.GetString($bytes).IndexOf('Ligne 30', [System.StringComparison]::Ordinal)
    if ($at -lt 0) { throw 'texte.txt is not stored as it is in abimee.zip' }
    $bytes[$at] = $bytes[$at] -bxor 1
    [System.IO.File]::WriteAllBytes($damaged, $bytes)
    & 7z t $damaged | Out-File -Append (Join-Path $Out 'fixtures.log')
    if ($LASTEXITCODE -eq 0) { throw '7-Zip finds nothing wrong in abimee.zip' }
    $f
}

# What is under $Dir: relative path and SHA-256, one line each, sorted.
function Get-Tree([string]$Dir) {
    @(Get-ChildItem -Recurse -File -Force $Dir | ForEach-Object {
            '{0} {1}' -f [System.IO.Path]::GetRelativePath($Dir, $_.FullName), (Get-FileHash $_.FullName).Hash
        } | Sort-Object)
}
