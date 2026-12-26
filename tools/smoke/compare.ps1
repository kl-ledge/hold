# « Comparer les dossiers » (lot 8) on two folders of its own: Maj F2, the lines, F3 over the window and back,
# « Synchroniser… » and its confirmation, then Ctrl Z. Dot-sourced by smoke.ps1.
#
# Neither the « Asymétrique » deletion nor a replaced file is driven here: both go through the recycle bin, which
# the runner does not offer for sure. Only copies, which Ctrl Z takes away without it.

# Opens $Path in a tab of its own in the active pane, the way a second launch does.
function Open-CompareTab([string]$Path) {
    Invoke-SecondLaunch "`"$Path`""
    Wait-Listed $Path
}

# The window's lines, as the page draws them: the name on each side, the sign.
function Get-CompareRows {
    @(Read-Page @"
[...document.querySelectorAll('.hold-cmp-row:not(.is-head):not(.is-dir)')].map((r) => {
    const names = r.querySelectorAll('.is-name');
    return { left: names[0]?.firstChild?.textContent ?? '', sign: r.querySelector('.hold-cmp-way')?.textContent ?? '', right: names[names.length - 1]?.firstChild?.textContent ?? '' };
})
"@)
}

function Test-Compare([string]$Work) {
    $L = Join-Path $Work 'hold-cmp-gauche'
    $R = Join-Path $Work 'hold-cmp-droite'
    New-Item -ItemType Directory -Force $L, $R | Out-Null
    $same = (Get-Date).AddDays(-3)
    foreach ($dir in $L, $R) {
        $common = Join-Path $dir 'commun.txt'
        [System.IO.File]::WriteAllText($common, 'pareil des deux côtés')
        (Get-Item $common).LastWriteTime = $same
    }
    [System.IO.File]::WriteAllText((Join-Path $L 'gauche seule.txt'), 'Première ligne, à gauche seulement')
    [System.IO.File]::WriteAllText((Join-Path $R 'droite seule.txt'), 'Première ligne, à droite seulement')
    # (not $before: Step has one of its own, a number, which the steps' bodies would see instead)
    $trees = @{ Left = @(Get-Tree $L); Right = @(Get-Tree $R) }
    $after = @(Get-ChildItem -File $L, $R | Group-Object Name | ForEach-Object Name | Sort-Object)
    $script:CompareOpened = $false

    Step 'Maj F2 compares the folders of the two panes: the lines, the counts, the bilan' {
        Reset-Panes
        Open-CompareTab $L
        Send-Keys 'Tab'
        [void](Wait-Until 'the right pane is active' 5 { (Get-State).activePane -eq 1 })
        Open-CompareTab $R
        $script:CompareOpened = $true
        Send-Keys 'Shift+F2'
        $c = Wait-Until 'the window « Comparer les dossiers » opens' 5 { (Get-State).compare }
        Assert-That ($c.left -eq $L -and $c.right -eq $R) "the window compares « $($c.left) » and « $($c.right) »"
        [void](Wait-Until 'the comparison is over' 20 { $s = (Get-State).compare; $s -and -not $s.busy -and $s.shown -eq 2 })
        [void](Wait-Until 'the two lines are drawn' 5 { (Get-CompareRows).Count -eq 2 })
        Save-Shot 'compare-window'
        $c = (Get-State).compare
        Assert-That ($c.counts.right -eq 1 -and $c.counts.left -eq 1 -and $c.counts.equal -eq 1 -and $c.counts.differs -eq 0) "the counts are $($c.counts | ConvertTo-Json -Compress)"
        $rows = Get-CompareRows | ForEach-Object { "$($_.left)|$($_.sign)|$($_.right)" }
        # (« = » is not shown at first; the lines come by name, both sides interleaved: decision 142)
        Assert-That (($rows -join ' ; ') -eq '—|←|droite seule.txt ; gauche seule.txt|→|—') "the lines are « $($rows -join ' ; ') »"
        Assert-That ((Get-Text '.hold-cmp-note') -match '1 copie vers la droite') "the bilan says « $(Get-Text '.hold-cmp-note') »"
        Assert-That (Read-Page "document.activeElement === document.querySelector('.hold-cmp-table')") 'the list does not have the keyboard'
    }
    Step 'F3 on a line opens the viewer over the window; Escape comes back to the list' {
        Assert-That ([bool](Get-State).compare) 'the window is not open'
        # (the cursor is on the first line: droite seule.txt, which has no left side: the viewer shows the right one)
        Send-Keys 'Home'
        Send-Keys 'F3'
        [void](Wait-Until 'the viewer shows droite seule.txt' 10 { (Get-Text '.hold-viewer .hold-view-text') -match 'à droite seulement' })
        Save-Shot 'compare-viewer'
        Assert-That ([bool](Get-State).compare) 'the window closed under the viewer'
        Assert-That (Read-Page "!!document.querySelector('.hold-cmp-under')") 'the window is not under the viewer'
        Send-Keys 'Escape'
        [void](Wait-Until 'Escape closes the viewer' 5 { -not (Get-State).viewer -and -not (Read-Page "!!document.querySelector('.hold-viewer')") })
        [void](Wait-Until 'the list has the keyboard again' 5 { Read-Page "document.activeElement === document.querySelector('.hold-cmp-table')" })
        Assert-That ([bool](Get-State).compare) 'Escape closed the window as well'
        Save-Shot 'compare-viewer-closed'
    }
    Step '« Synchroniser… », its confirmation, « Synchroniser »: each folder gets the other one''s file' {
        Assert-That ([bool](Get-State).compare) 'the window is not open'
        Invoke-WindowButton 'Synchroniser…'
        $ask = Wait-Until 'the confirmation can go' 10 { $a = (Get-State).compare.confirm; if ($a -and $a.canGo) { $a } }
        Assert-That (-not $ask.bin) 'the confirmation offers to delete'
        Assert-That ($ask.button -eq 'Synchroniser') "its button says « $($ask.button) »"
        Assert-That ((Get-Plain $ask.toRight.label) -match '^Copier vers la droite : 1 fichier') "« $($ask.toRight.label) »"
        Assert-That ((Get-Plain $ask.toLeft.label) -match '^Copier vers la gauche : 1 fichier') "« $($ask.toLeft.label) »"
        # (Entrée on the first box does nothing: a synchronisation is never one key away)
        [void](Wait-Until 'a box has the keyboard' 5 { Read-Page "document.activeElement?.type === 'checkbox'" })
        Save-Shot 'compare-confirm'
        Invoke-WindowButton 'Synchroniser'
        [void](Wait-Until 'the window closes' 5 { -not (Get-State).compare })
        try { [void](Wait-Until 'both folders hold the three files' 20 {
                    (((Get-ChildItem -File $L).Name | Sort-Object) -join '|') -eq ($after -join '|') -and
                    (((Get-ChildItem -File $R).Name | Sort-Object) -join '|') -eq ($after -join '|')
                }) }
        catch { throw "after the synchronisation, left: $((Get-ChildItem $L).Name -join ', '); right: $((Get-ChildItem $R).Name -join ', ')" }
        Wait-Answered
        Save-Shot 'compare-synced'
        Assert-That ((Read-File (Join-Path $R 'gauche seule.txt')) -eq 'Première ligne, à gauche seulement') 'the copy to the right is not the file'
        Assert-That ((Read-File (Join-Path $L 'droite seule.txt')) -eq 'Première ligne, à droite seulement') 'the copy to the left is not the file'
        $cards = @((Get-State).ops.cards)
        Assert-That ($cards.Count -le 1) "the synchronisation made $($cards.Count) cards, one expected"
    }
    Step 'Ctrl Z undoes the whole synchronisation, both ways' {
        Send-Keys 'Ctrl+Z'
        [void](Wait-Until 'Ctrl Z takes both copies away' 20 { (Test-Tree $trees.Left $L) -and (Test-Tree $trees.Right $R) })
        Save-Shot 'compare-undone'
    }

    # (the two tabs, closed again whatever failed: the next checks count the tabs)
    if ($script:CompareOpened) {
        try {
            for ($i = 0; $i -lt 4 -and ((Get-State).compare -or (Get-State).viewer); $i++) { Send-Keys 'Escape'; Start-Sleep -Milliseconds 300 }
            foreach ($pane in 1, 0) {
                $s = Get-State
                if ($s.activePane -ne $pane) { Send-Keys 'Tab'; [void](Wait-Until "pane $pane is active" 5 { (Get-State).activePane -eq $pane }) }
                $t = (Get-State).panes[$pane]
                if (@($t.tabs).Count -gt 1 -and $t.tab.path -in $L, $R) {
                    $n = @($t.tabs).Count
                    Send-Keys 'Ctrl+W'
                    [void](Wait-Until "the tab of pane $pane closes" 5 { @((Get-State).panes[$pane].tabs).Count -eq $n - 1 })
                }
            }
        }
        catch { Write-Host "the compared folders' tabs: $_" }
    }
}
