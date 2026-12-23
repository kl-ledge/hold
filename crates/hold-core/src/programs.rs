//! What Hold never runs from an archive (the owner's decision of 2026-12-22): a program, a
//! script, or a file that makes Windows run or mount something. By the name alone, as Windows
//! will read it once the file is extracted; nothing is read from the disk.

/// Whether opening a file of this name would run or mount something. `pathext` is Windows' own
/// list (`.COM;.EXE;…`), to which programs installed since add their scripts.
///
/// Every way Windows, or an extraction, may read the name counts, and one that gives a program is
/// enough: with or without what follows a `:`, the dots, spaces and invisible letters at the end.
pub fn is_program(name: &str, pathext: &str) -> bool {
    let stream = name.split(':').next().unwrap_or_default();
    [name, stream].iter().any(|name| {
        // (letters that show nothing, or turn the text round: `facture_<RLO>fdp.exe`)
        let plain: String = name.chars().filter(|&c| !is_unseen(c)).collect();
        let plain = plain.trim_end_matches(|c: char| c == '.' || c.is_whitespace());
        let Some((_, ext)) = plain.rsplit_once('.') else {
            return false;
        };
        let ext = ext.trim();
        // (`a.txt.{…}`: the type of a class, whichever it is)
        ext.starts_with('{')
            || PROGRAMS.iter().any(|p| p.eq_ignore_ascii_case(ext))
            || pathext.split(';').any(|p| {
                let p = p.trim().strip_prefix('.').unwrap_or_default();
                !p.is_empty() && p.eq_ignore_ascii_case(ext)
            })
    })
}

/// Control and format characters: not one is seen, and some change the order of the others.
fn is_unseen(c: char) -> bool {
    c.is_control()
        || matches!(c,
            '\u{ad}' | '\u{61c}' | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}' | '\u{feff}' | '\u{fff9}'..='\u{fffb}' | '\u{e0000}'..='\u{e007f}')
}

/// The extensions of what Windows runs, installs or mounts when it opens it, those of the usual
/// languages included.
const PROGRAMS: &[&str] = &[
    // programs and what stands for one
    "exe",
    "com",
    "scr",
    "pif",
    "cpl",
    "gadget",
    "application",
    "appref-ms",
    "lnk",
    "url",
    "website",
    "scf",
    "xll",
    "dll",
    "ocx",
    "sys",
    "drv",
    "xbap",
    "wsb",
    "job",
    // Office's add-ins and compiled applications (its documents, macros or not, open with the
    // mark of the web, by which it asks)
    "vsto",
    "xla",
    "xlam",
    "ppa",
    "ppam",
    "wll",
    "accde",
    "accdr",
    // scripts of Windows
    "bat",
    "cmd",
    "ps1",
    "ps1xml",
    "psm1",
    "psd1",
    "pssc",
    "psc1",
    "cdxml",
    "vbs",
    "vbe",
    "vb",
    "js",
    "jse",
    "ws",
    "wsf",
    "wsh",
    "wsc",
    "sct",
    "hta",
    "msc",
    "chm",
    "hlp",
    "inf",
    "reg",
    // installers
    "msi",
    "msp",
    "mst",
    "msu",
    "msix",
    "msixbundle",
    "appx",
    "appxbundle",
    "appinstaller",
    "vsix",
    "ppkg",
    // files that send the shell elsewhere, or change its settings
    "library-ms",
    "search-ms",
    "searchconnector-ms",
    "osdx",
    "settingcontent-ms",
    "theme",
    "themepack",
    "deskthemepack",
    "msstyles",
    "rdp",
    "rat",
    "mlc",
    "diagcab",
    "diagcfg",
    "diagpkg",
    // other languages, which run on a double click once installed
    "jar",
    "jnlp",
    "py",
    "pyw",
    "pyc",
    "pyz",
    "pyzw",
    "pl",
    "rb",
    "sh",
    "bash",
    "ahk",
    "au3",
    // disks: Windows mounts them, out of Hold's sight, and what is in them may lose the mark
    "iso",
    "img",
    "vhd",
    "vhdx",
    "vhds",
    "avhd",
    "avhdx",
];

#[cfg(test)]
mod tests {
    use super::*;

    const PATHEXT: &str = ".COM;.EXE;.BAT;.CMD;.VBS;.JS;.WS;.MSC;.TCL";

    #[test]
    fn what_windows_runs_is_a_program() {
        for name in [
            "setup.exe",
            "SETUP.EXE",
            "a.pdf.exe",
            "photo.jpg.scr",
            "a.lnk",
            "lien.url",
            "a.jar",
            "a.ps1",
            "a.PsD1",
            "a.reg",
            "a.msi",
            "a.msc",
            "a.scf",
            "a.appref-ms",
            "a.library-ms",
            "a.settingcontent-ms",
            "a.py",
            "a.sh",
            "a.xll",
            "a.xbap",
            "a.vsto",
            "a.vsix",
            "a.wsb",
            "a.msstyles",
            "a.osdx",
            "a.rdp",
            "a.rat",
            "a.mlc",
            "a.ppkg",
            "a.job",
            // Office's add-ins and compiled applications
            "a.xla",
            "a.XLAM",
            "a.ppa",
            "a.ppam",
            "a.wll",
            "a.accde",
            "a.accdr",
            // mounts a drive, outside Hold
            "a.vhds",
            "a.avhd",
            "a.avhdx",
            "a.iso",
            "a.IMG",
            "a.vhd",
            "a.vhdx",
            // Windows' list says so
            "a.tcl",
            // Win32 drops the final dots and spaces, and reads `:` as a stream
            "a.exe.",
            "a.exe ",
            "a.exe. . ",
            "a.exe:x",
            "a.txt:b.exe",
            // the text turned round: shown as `facture_exe.pdf`
            "facture_\u{202e}fdp.exe",
            "a.\u{202e}exe",
            "a.e\u{200b}xe",
            "a.exe\u{200f}",
            "a.txt\u{0}.exe",
            // the type a file has by its class
            "a.txt.{00021401-0000-0000-C000-000000000046}",
            ".exe",
        ] {
            assert!(is_program(name, PATHEXT), "{name:?}");
        }
    }

    #[test]
    fn documents_are_not() {
        for name in [
            "rapport.pdf",
            "a.docx",
            // (macros or not: Office asks, by the mark of the web)
            "a.xlsm",
            "a.docm",
            "a.pptm",
            "mer.jpg",
            "film.mkv",
            "page.html",
            "lisez.txt",
            "exe",
            "a.exe.txt",
            "a.exemple",
            "photos.zip",
            "a.7z",
            "LICENSE",
            "a.tcl.gz",
            "",
            "a.",
            "...",
        ] {
            assert!(!is_program(name, PATHEXT), "{name:?}");
        }
        // (without the variable, its text stays as it was asked)
        assert!(!is_program("a.tcl", "%PATHEXT%"));
        assert!(is_program("a.exe", "%PATHEXT%"));
        assert!(!is_program("a", ";;.;"));
    }
}
