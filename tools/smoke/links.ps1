# « Créer un lien » (lot 8) in two folders of its own: Ctrl Maj F5 on a folder and a file, the window and what Windows
# allows, then « Créer 2 raccourcis »: two .lnk files that open the originals. Dot-sourced by smoke.ps1.
#
# Only shortcuts are made: symbolic links depend on the runner's developer mode, which the test never writes (nothing
# in the registry, decision 85). Ctrl Z is not driven: it sends the links to the recycle bin (decision 95), which the
# runner does not offer for sure. The folders go with the work folder.

# Opens $Path in a tab of its own in the active pane, the way a second launch does.
function Open-LinkTab([string]$Path) {
    Invoke-SecondLaunch "`"$Path`""
    Wait-Listed $Path
}

function Test-Links([string]$Work) {
    $S = Join-Path $Work 'hold-lien-source'
    $D = Join-Path $Work 'hold-lien-dest'
    New-Item -ItemType Directory -Force (Join-Path $S 'Photos'), $D | Out-Null
    [System.IO.File]::WriteAllText((Join-Path $S 'lettre.txt'), 'Une lettre')
    $script:LinksOpened = $false

    Step 'Ctrl Maj F5 on a folder and a file: the window, the kinds Windows allows, the names' {
        Reset-Panes
        Open-LinkTab $S
        $script:LinksOpened = $true
        Send-Keys 'Tab'
        [void](Wait-Until 'the right pane is active' 5 { (Get-State).activePane -eq 1 })
        Open-LinkTab $D
        Send-Keys 'Tab'
        [void](Wait-Until 'the left pane is active again' 5 { (Get-State).activePane -eq 0 })
        Assert-That ((Get-Tab).path -eq $S) "the left pane shows « $((Get-Tab).path) »"
        # (.., Photos, lettre.txt: Insert marks the two and goes down)
        Send-Keys 'Home'
        Send-Keys 'Down'
        Send-Keys 'Insert'
        Send-Keys 'Insert'
        [void](Wait-Until 'Photos and lettre.txt are marked' 5 { (Get-Tab).marked -eq 2 })
        Send-Keys 'Ctrl+Shift+F5'
        $l = Wait-Until 'the window « Créer un lien » opens' 5 { (Get-State).link }
        Assert-That ($l.title -eq 'Créer un lien vers 2 éléments') "the title is « $($l.title) »"
        Assert-That ($l.dest -eq $D) "the links go to « $($l.dest) »"
        Assert-That ($l.kind -eq 'shortcut') "the kind chosen is « $($l.kind) »"
        # (what Windows allows comes off its thread: until then every kind but the shortcut is greyed without a reason)
        $l = Wait-Until 'Windows has told what it allows' 10 { $v = (Get-State).link; if ($v -and $v.canCreate) { $v } }
        $kinds = @($l.kinds | ForEach-Object { $_.kind })
        Assert-That (($kinds -join ',') -eq 'shortcut,symbolic,junction,hard') "the kinds are $($kinds -join ', ')"
        Assert-That ($null -eq $l.kinds[0].refusal) "the shortcut is greyed: « $($l.kinds[0].refusal) »"
        Assert-That ($l.kinds[2].refusal -match '« lettre\.txt » est un fichier') "the junction says « $($l.kinds[2].refusal) »"
        Assert-That ($l.kinds[3].refusal -match '« Photos » est un dossier') "the hard link says « $($l.kinds[3].refusal) »"
        $names = @($l.lines | ForEach-Object { "$($_.from)>$($_.to)" })
        Assert-That (($names -join ' ; ') -eq 'Photos>Photos - Raccourci.lnk ; lettre.txt>lettre - Raccourci.lnk') "the names are « $($names -join ' ; ') »"
        Assert-That ($l.button -eq 'Créer 2 raccourcis') "the button says « $($l.button) »"
        [void](Wait-Until 'the four kinds are drawn' 5 { (Read-Page "document.querySelectorAll('.hold-link-kind').length") -eq 4 })
        [void](Wait-Until 'the shortcut has the keyboard' 5 { Read-Page "document.activeElement?.type === 'radio' && document.activeElement.checked" })
        Assert-That ((Get-Text '.hold-link-path') -eq $D) "« Dans » shows « $(Get-Text '.hold-link-path') »"
        Save-Shot 'link-window'
    }
    Step '« Créer 2 raccourcis »: two .lnk files in the other pane''s folder, opening the originals' {
        Assert-That ([bool](Get-State).link) 'the window is not open'
        Invoke-WindowButton 'Créer 2 raccourcis'
        [void](Wait-Until 'the window closes' 5 { -not (Get-State).link })
        $made = @{ (Join-Path $D 'Photos - Raccourci.lnk') = (Join-Path $S 'Photos'); (Join-Path $D 'lettre - Raccourci.lnk') = (Join-Path $S 'lettre.txt') }
        try { [void](Wait-Until 'the two shortcuts are made' 20 { @($made.Keys | Where-Object { Test-Path -LiteralPath $_ }).Count -eq 2 }) }
        catch { throw "after « Créer », the folder holds: $((Get-ChildItem $D).Name -join ', ')" }
        Wait-Answered
        Save-Shot 'link-made'
        $shell = New-Object -ComObject WScript.Shell
        foreach ($lnk in $made.Keys) {
            $target = $shell.CreateShortcut($lnk).TargetPath
            Assert-That ($target -eq $made[$lnk]) "« $(Split-Path -Leaf $lnk) » opens « $target »"
        }
        Assert-That (@(Get-ChildItem -Force $D).Count -eq 2) "the folder holds $((Get-ChildItem -Force $D).Name -join ', ')"
        Assert-That (Test-Path -LiteralPath (Join-Path $S 'lettre.txt')) 'the original went away'
    }

    # (the two tabs, closed again whatever failed: the next checks count the tabs)
    if ($script:LinksOpened) {
        try {
            for ($i = 0; $i -lt 3 -and (Get-State).link; $i++) { Send-Keys 'Escape'; Start-Sleep -Milliseconds 300 }
            foreach ($pane in 0, 1) {
                $s = Get-State
                if ($s.activePane -ne $pane) { Send-Keys 'Tab'; [void](Wait-Until "pane $pane is active" 5 { (Get-State).activePane -eq $pane }) }
                $t = (Get-State).panes[$pane]
                if (@($t.tabs).Count -gt 1 -and $t.tab.path -in $S, $D) {
                    $n = @($t.tabs).Count
                    Send-Keys 'Ctrl+W'
                    [void](Wait-Until "the tab of pane $pane closes" 5 { @((Get-State).panes[$pane].tabs).Count -eq $n - 1 })
                }
            }
        }
        catch { Write-Host "the link folders' tabs: $_" }
    }
}
