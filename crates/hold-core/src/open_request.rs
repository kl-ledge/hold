//! What a launch of `hold.exe` asks: nothing but the window, a folder (`hold.exe "<dossier>"`),
//! a path to show in its folder (`hold.exe --select "<chemin>"`), or to run without the window,
//! for an agent (`hold.exe --background`). Pure text: no disk.

use std::path::Path;

use crate::path;

/// What a launch of `hold.exe` asks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpenRequest {
    /// The window alone.
    Front,
    /// This folder.
    Folder(String),
    /// This file or folder, under the cursor in the folder that holds it.
    Select(String),
    /// Nothing on screen: an agent calls, and no Hold runs. Of one that runs already, nothing.
    Background,
}

/// Reads `args`, without the program's name; `cwd` is the folder the command was run in.
///
/// An unknown option is skipped, and only the first folder counts. A path asked with
/// `--background` is shown: the window comes. The path given back is
/// tidied ([`path::clean`]), or as it came when it cannot be one: the state then says so.
pub fn parse(args: impl IntoIterator<Item = String>, cwd: &str) -> OpenRequest {
    let mut args = args.into_iter();
    let mut folder = None;
    let mut background = false;
    while let Some(arg) = args.next() {
        if arg == "--select" {
            if let Some(path) = args.next().filter(|p| !p.is_empty()) {
                return OpenRequest::Select(absolute(&path, cwd));
            }
        } else if arg == "--background" {
            background = true;
        } else if folder.is_none() && !arg.is_empty() && !arg.starts_with('-') {
            folder = Some(absolute(&arg, cwd));
        }
    }
    match folder {
        Some(folder) => OpenRequest::Folder(folder),
        None if background => OpenRequest::Background,
        None => OpenRequest::Front,
    }
}

/// `arg` made absolute from `cwd`. A trailing `"` is the end of `"D:\"` or `"D:\Projets\"`,
/// whose `\"` Windows reads as a quote: the backslash is put back.
fn absolute(arg: &str, cwd: &str) -> String {
    let arg = match arg.strip_suffix('"') {
        Some(rest) => format!("{rest}\\"),
        None => arg.to_string(),
    };
    let from = |base: &Path| path::clean(&path::join(base, &arg).to_string_lossy());
    let whole = path::clean(&arg).or_else(|| {
        if arg.contains(':') || arg.starts_with(r"\\") || arg.starts_with("//") {
            None
        } else if arg.starts_with(['\\', '/']) {
            path::root(Path::new(cwd)).and_then(|root| from(&root))
        } else {
            from(Path::new(cwd))
        }
    });
    whole.map_or(arg, |p| p.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::OpenRequest::{Background, Folder, Front, Select};
    use super::*;

    fn read(args: &[&str]) -> OpenRequest {
        parse(args.iter().map(|a| (*a).to_string()), r"D:\Projets")
    }

    fn folder(path: &str) -> OpenRequest {
        Folder(path.into())
    }

    fn select(path: &str) -> OpenRequest {
        Select(path.into())
    }

    #[test]
    fn nothing_asks_for_the_window() {
        assert_eq!(read(&[]), Front);
        assert_eq!(read(&["--x"]), Front);
        assert_eq!(read(&["--select"]), Front);
        assert_eq!(read(&[""]), Front);
    }

    #[test]
    fn background_is_read() {
        assert_eq!(read(&["--background"]), Background);
        assert_eq!(read(&["--x", "--background", ""]), Background);
        // what shows something wins
        assert_eq!(read(&["--background", r"E:\x"]), folder(r"E:\x"));
        assert_eq!(read(&[r"E:\x", "--background"]), folder(r"E:\x"));
        let both = ["--background", "--select", r"D:\a\f"];
        assert_eq!(read(&both), select(r"D:\a\f"));
        assert_eq!(read(&["--background", "--select"]), Background);
    }

    #[test]
    fn a_folder() {
        assert_eq!(read(&[r"E:\photos"]), folder(r"E:\photos"));
        assert_eq!(read(&["--x", r"E:\photos"]), folder(r"E:\photos"));
        assert_eq!(read(&[r"\\nas\photos\"]), folder(r"\\nas\photos"));
    }

    #[test]
    fn a_path_to_select() {
        let path = r"D:\a\été, 1 | 2.txt";
        assert_eq!(read(&["--select", path]), select(path));
    }

    #[test]
    fn select_wins_over_a_folder() {
        assert_eq!(read(&[r"E:\x", "--select", r"D:\a\f"]), select(r"D:\a\f"));
    }

    #[test]
    fn a_quoted_root_keeps_its_backslash() {
        // `hold.exe "D:\"`: Windows reads `\"` as a quote, the argument comes as `D:"`
        assert_eq!(read(&[r#"D:""#]), folder(r"D:\"));
        assert_eq!(read(&[r#"D:\Projets\""#]), folder(r"D:\Projets"));
        assert_eq!(read(&["--select", r#"D:\a\""#]), select(r"D:\a"));
    }

    #[test]
    fn a_bare_drive_is_its_root() {
        assert_eq!(read(&["d:"]), folder(r"D:\"));
        assert_eq!(read(&["--select", "D:"]), select(r"D:\"));
    }

    #[test]
    fn a_relative_path_starts_from_the_folder() {
        assert_eq!(read(&["berth"]), folder(r"D:\Projets\berth"));
        assert_eq!(read(&["."]), folder(r"D:\Projets"));
        assert_eq!(read(&[r"..\x"]), folder(r"D:\x"));
        assert_eq!(read(&[r"\x"]), folder(r"D:\x"));
        assert_eq!(read(&["--select", "f.txt"]), select(r"D:\Projets\f.txt"));
    }

    #[test]
    fn a_path_that_cannot_be_is_kept() {
        assert_eq!(read(&["D:x"]), folder("D:x"));
    }
}
