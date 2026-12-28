//! Windows paths as text: roots, parents, the breadcrumb, the drive and path line.
//!
//! Written on strings with `\` as the separator whatever the platform, so that the rules
//! run in the Linux tests. Hold's paths are absolute and kept without the `\\?\` prefix
//! (see [`clean`]); `hold-win` adds it at the system boundary.

use std::path::{Path, PathBuf};

/// One segment of the breadcrumb: what it shows and where a click on it goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Segment {
    /// The text shown: `D:`, a folder's name, or `\\server\share` for a share's root.
    pub name: String,
    /// The folder it opens.
    pub path: PathBuf,
}

/// The root of a path and the names under it, as [`parse`] reads them.
struct Parts {
    /// `D:` for a drive, `\\server\share` for a share, `\\server` for a server's list of shares.
    root: String,
    /// The names under the root, `.` and `..` resolved.
    names: Vec<String>,
}

impl Parts {
    /// The root as a folder: `D:\` or `\\server\share`.
    fn root_folder(&self) -> String {
        if self.root.ends_with(':') {
            format!("{}\\", self.root)
        } else {
            self.root.clone()
        }
    }

    /// The path of the root and the first `n` names.
    fn render(&self, n: usize) -> PathBuf {
        if n == 0 {
            return PathBuf::from(self.root_folder());
        }
        let mut out = self.root.clone();
        for name in &self.names[..n] {
            out.push('\\');
            out.push_str(name);
        }
        PathBuf::from(out)
    }
}

/// Reads an absolute drive or UNC path (see [`clean`]).
fn parse(path: &str) -> Option<Parts> {
    let s = path.replace('/', "\\");
    let s = if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = s.strip_prefix(r"\\?\") {
        rest.to_string()
    } else {
        s
    };
    let (root, rest) = if let Some(body) = s.strip_prefix(r"\\") {
        let mut it = body.split('\\').filter(|x| !x.is_empty());
        let server = it.next()?;
        if server == "?" || server == "." {
            return None;
        }
        // (nothing is above a server: `\\nas\..` is `\\nas`)
        match it.find(|x| !matches!(*x, "." | "..")) {
            Some(share) => (format!(r"\\{server}\{share}"), it.collect::<Vec<_>>()),
            None => (format!(r"\\{server}"), Vec::new()),
        }
    } else {
        let b = s.as_bytes();
        if b.len() < 2 || !b[0].is_ascii_alphabetic() || b[1] != b':' {
            return None;
        }
        let rest = &s[2..];
        // `C:relatif` is relative to the drive's current folder: refused
        if !rest.is_empty() && !rest.starts_with('\\') {
            return None;
        }
        (
            s[..2].to_ascii_uppercase(),
            rest.split('\\').filter(|x| !x.is_empty()).collect(),
        )
    };
    let mut names: Vec<String> = Vec::new();
    for name in rest {
        match name {
            "." => {}
            ".." => {
                names.pop();
            }
            name => names.push(name.to_string()),
        }
    }
    Some(Parts { root, names })
}

fn parts(path: &Path) -> Option<Parts> {
    parse(path.to_str()?)
}

/// Tidies an absolute path typed, passed in or listed: `/` becomes `\`, doubled
/// separators collapse, `.` and `..` resolve lexically, the drive letter is upper case,
/// the `\\?\` and `\\?\UNC\` prefixes are dropped, and there is no trailing separator
/// except on a drive's root. A server alone (`\\nas`) is a path: the list of its shares.
/// `None` for anything that is not an absolute drive or UNC path.
pub fn clean(path: &str) -> Option<PathBuf> {
    let p = parse(path)?;
    Some(p.render(p.names.len()))
}

/// The root of `path`'s volume: `D:\` or `\\server\share`.
pub fn root(path: &Path) -> Option<PathBuf> {
    parts(path).map(|p| p.render(0))
}

/// The server `path` is alone (`nas` for `\\nas`), whose folders are its shares; `None` for
/// every other path, a share included.
pub fn server(path: &Path) -> Option<String> {
    let root = parts(path)?.root;
    let name = root.strip_prefix(r"\\")?;
    (!name.contains('\\')).then(|| name.to_string())
}

/// Whether `path` is of Windows' own server for WSL, `\\wsl.localhost` or `\\wsl$`, whose shares
/// are the Linux distributions.
pub fn is_wsl(path: &Path) -> bool {
    parts(path).is_some_and(|p| {
        let server = p.root.trim_start_matches('\\').split('\\').next();
        server.is_some_and(|s| {
            s.eq_ignore_ascii_case("wsl.localhost") || s.eq_ignore_ascii_case("wsl$")
        })
    })
}

/// `path` with one of the two names of Windows' server for WSL, `\\\\wsl.localhost`, for both: they
/// lead to the same distributions.
pub fn one_wsl(path: PathBuf) -> PathBuf {
    let text = path.to_string_lossy();
    match text.get(..7) {
        Some(server) if server.eq_ignore_ascii_case(r"\\wsl$\") => {
            PathBuf::from(format!(r"\\wsl.localhost\{}", &text[7..]))
        }
        _ => path,
    }
}

/// Where going up from `path` leads: its [`parent`], or for a share its server's list. Only for
/// moving about: an operation on files stops at the share, which is its volume.
pub fn up(path: &Path) -> Option<PathBuf> {
    parent(path).or_else(|| {
        let root = parts(path)?.root;
        let (server, _) = root.strip_prefix(r"\\")?.split_once('\\')?;
        Some(PathBuf::from(format!(r"\\{server}")))
    })
}

/// A remote source's path (`<sftp c1>/var/www`, decision 162), as its root (`<sftp c1>`) and
/// its path on the server (`/var/www`, always from `/`, without a trailing `/` but at the
/// root). Its separator is `/` and its names keep their case: a server tells `A.txt` from
/// `a.txt`.
fn remote(path: &Path) -> Option<(&str, &str)> {
    let text = path.to_str()?;
    if !text.starts_with('<') {
        return None;
    }
    let end = text.find('>')?;
    let (root, rest) = text.split_at(end + 1);
    if !rest.starts_with('/') || root.contains(['/', '\\']) {
        return None;
    }
    let rest = rest.trim_end_matches('/');
    Some((root, if rest.is_empty() { "/" } else { rest }))
}

/// A remote path with its server's path `rest`.
fn remote_path(root: &str, rest: &str) -> PathBuf {
    PathBuf::from(format!("{root}{rest}"))
}

/// The folder above `path`; `None` at a drive's root, a share's root and a server.
pub fn parent(path: &Path) -> Option<PathBuf> {
    if let Some((root, rest)) = remote(path) {
        return match rest.rsplit_once('/')? {
            (_, "") => None,
            ("", _) => Some(remote_path(root, "/")),
            (above, _) => Some(remote_path(root, above)),
        };
    }
    let p = parts(path)?;
    let n = p.names.len().checked_sub(1)?;
    Some(p.render(n))
}

/// The last name of `path`; `None` for a root.
pub fn file_name(path: &Path) -> Option<&str> {
    if let Some((_, rest)) = remote(path) {
        return rest.rsplit('/').next().filter(|name| !name.is_empty());
    }
    if !has_parent_row(path) {
        return None;
    }
    path.to_str()?
        .trim_end_matches(['\\', '/'])
        .rsplit(['\\', '/'])
        .next()
}

/// `path` with `name` added under it.
pub fn join(path: &Path, name: &str) -> PathBuf {
    // (a search's results hold whole paths for names. No name in a folder or an archive
    // holds a `\`, so a member named `C:` stays inside its archive)
    if name.contains('\\') && parse(name).is_some() {
        return PathBuf::from(name);
    }
    if let Some((root, rest)) = remote(path) {
        let rest = rest.trim_end_matches('/');
        return remote_path(root, &format!("{rest}/{name}"));
    }
    let base = path.to_string_lossy();
    PathBuf::from(format!("{}\\{name}", base.trim_end_matches('\\')))
}

/// Whether the list shows `..` in `path`: everywhere but at a drive's root and a share's
/// root (`\\server\share`).
pub fn has_parent_row(path: &Path) -> bool {
    parts(path).is_some_and(|p| !p.names.is_empty())
}

/// Whether `path` is a drive's root or a share's, where the list's first row stands for the
/// whole drive or share. Neither a server alone nor a remote source's root.
pub fn is_root(path: &Path) -> bool {
    server(path).is_none() && parts(path).is_some_and(|p| p.names.is_empty())
}

/// The name of a root's row: `D:\`, or the share's (`partage` for `\\nas\partage`).
pub fn root_name(path: &Path) -> String {
    let text = path.to_string_lossy();
    match text.strip_prefix(r"\\") {
        Some(share) => share.rsplit('\\').next().unwrap_or(share).to_string(),
        None => text.into_owned(),
    }
}

/// The breadcrumb of `path`: `D: › Projets › berth`.
pub fn breadcrumb(path: &Path) -> Vec<Segment> {
    let Some(p) = parts(path) else {
        return Vec::new();
    };
    let mut out = vec![Segment {
        name: p.root.clone(),
        path: p.render(0),
    }];
    out.extend(p.names.iter().enumerate().map(|(i, name)| Segment {
        name: name.clone(),
        path: p.render(i + 1),
    }));
    out
}

/// The drive's chip in the drive and path line: `D:`, or `\\server\share`.
pub fn drive_label(path: &Path) -> String {
    parts(path).map_or_else(|| path.to_string_lossy().into_owned(), |p| p.root)
}

/// The path in the drive and path line: `D:\Projets\berth\*.*`.
pub fn star_path(path: &Path) -> String {
    let shown = parts(path).map_or_else(|| path.to_path_buf(), |p| p.render(p.names.len()));
    format!("{}\\*.*", shown.to_string_lossy().trim_end_matches('\\'))
}

/// A tab's title: the folder's name, or the drive (`D:`) for a drive's root.
pub fn title(path: &Path) -> String {
    match parts(path) {
        Some(Parts { names, .. }) if !names.is_empty() => names[names.len() - 1].clone(),
        Some(p) => p.root,
        None => path.to_string_lossy().into_owned(),
    }
}

/// Whether two paths name the same folder, without case, as Windows compares them; a remote
/// source's with its case, as its server does.
pub fn same(a: &Path, b: &Path) -> bool {
    match (folded(a), folded(b)) {
        (Some(a), Some(b)) => a == b,
        _ => a == b,
    }
}

fn folded(path: &Path) -> Option<String> {
    if let Some((root, rest)) = remote(path) {
        return Some(format!("{root}{rest}"));
    }
    parts(path).map(|p| p.render(p.names.len()).to_string_lossy().to_lowercase())
}

/// What two paths have in common when they are the [`same`]: to look one up among many.
pub fn key(path: &Path) -> String {
    folded(path).unwrap_or_else(|| path.to_string_lossy().into_owned())
}

/// Where `path` is under `top`, its names joined with `/`: `""` for `top` itself. `None` when it
/// is elsewhere. Names are compared without case.
pub fn below(top: &Path, path: &Path) -> Option<String> {
    let (top, path) = (parts(top)?, parts(path)?);
    let same = |a: &String, b: &String| a == b || a.to_lowercase() == b.to_lowercase();
    (same(&top.root, &path.root)
        && top.names.len() <= path.names.len()
        && top.names.iter().zip(&path.names).all(|(a, b)| same(a, b)))
    .then(|| path.names[top.names.len()..].join("/"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> PathBuf {
        PathBuf::from(s)
    }

    fn c(s: &str) -> Option<String> {
        clean(s).map(|p| p.to_string_lossy().into_owned())
    }

    #[test]
    fn clean_paths() {
        assert_eq!(c("C:/Users/x/./y/../z/").as_deref(), Some(r"C:\Users\x\z"));
        assert_eq!(c(r"c:\\a\\b").as_deref(), Some(r"C:\a\b"));
        assert_eq!(c("d:").as_deref(), Some(r"D:\"));
        assert_eq!(c("D:/").as_deref(), Some(r"D:\"));
        assert_eq!(c(r"C:\..\..").as_deref(), Some(r"C:\"));
        assert_eq!(c(r"\\server\share").as_deref(), Some(r"\\server\share"));
        assert_eq!(c(r"\\server\share\").as_deref(), Some(r"\\server\share"));
        assert_eq!(
            c("//server/share/a/b/").as_deref(),
            Some(r"\\server\share\a\b")
        );
        assert_eq!(c(r"\\server\share\..").as_deref(), Some(r"\\server\share"));
        // a share named like a part of the server
        assert_eq!(
            c(r"\\wsl.localhost\wsl\home").as_deref(),
            Some(r"\\wsl.localhost\wsl\home")
        );
        assert_eq!(
            c("C:/Fotoğraflar/Été").as_deref(),
            Some(r"C:\Fotoğraflar\Été")
        );
    }

    #[test]
    fn a_server_alone_is_a_root() {
        for s in [
            r"\\nas",
            r"\\nas\",
            "//nas/",
            r"\\nas\..",
            r"\\nas\.",
            r"\\?\UNC\nas",
        ] {
            assert_eq!(c(s).as_deref(), Some(r"\\nas"), "{s}");
        }
        let nas = p(r"\\nas");
        assert_eq!(server(&nas).as_deref(), Some("nas"));
        assert_eq!(server(&p(r"\\nas\partage")), None);
        assert_eq!(server(&p(r"D:\")), None);
        assert_eq!(parent(&nas), None);
        assert_eq!(root(&nas), Some(nas.clone()));
        assert!(!has_parent_row(&nas));
        assert_eq!(file_name(&nas), None);
        assert_eq!(star_path(&nas), r"\\nas\*.*");
        assert_eq!(join(&nas, "partage"), p(r"\\nas\partage"));
        assert_eq!(up(&p(r"\\nas\partage")), Some(nas.clone()));
        assert_eq!(up(&p(r"\\nas\partage\x")), Some(p(r"\\nas\partage")));
        assert_eq!(up(&nas), None);
        assert_eq!(up(&p(r"D:\")), None);
        assert!(is_wsl(&p(r"\\WSL.localhost\Ubuntu")) && is_wsl(&p(r"\\wsl$")));
        assert!(!is_wsl(&nas) && !is_wsl(&p(r"D:\")));
    }

    #[test]
    fn verbatim_paths_are_read_as_plain_ones() {
        assert_eq!(
            c(r"\\?\D:\Projets\berth").as_deref(),
            Some(r"D:\Projets\berth")
        );
        assert_eq!(c(r"\\?\d:\").as_deref(), Some(r"D:\"));
        assert_eq!(
            c(r"\\?\UNC\nas\partage\x").as_deref(),
            Some(r"\\nas\partage\x")
        );
    }

    #[test]
    fn relative_and_odd_paths_are_refused() {
        for s in [
            "",
            "Projets",
            r"Projets\berth",
            r"..\x",
            r"\x",
            "C:relatif",
            r"\\",
            r"\\?",
            r"\\.",
            "ftp://h/x",
            "shell:Downloads",
            "1:\\",
        ] {
            assert_eq!(c(s), None, "{s:?}");
        }
    }

    #[test]
    fn parent_row_everywhere_but_at_a_root() {
        assert!(!has_parent_row(&p(r"D:\")));
        assert!(!has_parent_row(&p(r"\\nas\partage")));
        assert!(has_parent_row(&p(r"\\nas\partage\x")));
        assert!(has_parent_row(&p(r"D:\Projets")));
        assert!(
            has_parent_row(&p(r"\\?\D:\Projets")),
            "a verbatim path is read as D:\\Projets"
        );
        assert!(!has_parent_row(&p(r"\\?\D:\")));
        for (root, name) in [(r"D:\", r"D:\"), (r"\\nas\partage", "partage")] {
            assert!(is_root(&p(root)), "{root}");
            assert_eq!(root_name(&p(root)), name);
        }
        for other in [r"\\nas", r"D:\Projets", r"\\nas\partage\x", "<sftp c1>/"] {
            assert!(!is_root(&p(other)), "{other}");
        }
    }

    #[test]
    fn parents_and_roots() {
        assert_eq!(parent(&p(r"D:\Projets\berth")), Some(p(r"D:\Projets")));
        assert_eq!(parent(&p(r"D:\Projets")), Some(p(r"D:\")));
        assert_eq!(parent(&p(r"D:\")), None);
        assert_eq!(parent(&p(r"\\nas\partage\x")), Some(p(r"\\nas\partage")));
        assert_eq!(parent(&p(r"\\nas\partage")), None);
        assert_eq!(root(&p(r"D:\Projets\berth")), Some(p(r"D:\")));
        assert_eq!(root(&p(r"\\nas\partage\x\y")), Some(p(r"\\nas\partage")));
        assert_eq!(root(&p("relatif")), None);
    }

    #[test]
    fn names_titles_and_joins() {
        assert_eq!(file_name(&p(r"D:\Projets\berth")), Some("berth"));
        assert_eq!(file_name(&p(r"D:\")), None);
        assert_eq!(file_name(&p(r"\\nas\partage")), None);
        assert_eq!(title(&p(r"D:\Projets\berth")), "berth");
        assert_eq!(title(&p(r"D:\")), "D:");
        assert_eq!(title(&p(r"\\nas\partage")), r"\\nas\partage");
        assert_eq!(join(&p(r"D:\"), "Projets"), p(r"D:\Projets"));
        assert_eq!(join(&p(r"D:\Projets"), "berth"), p(r"D:\Projets\berth"));
        assert_eq!(join(&p(r"\\nas\partage"), "x"), p(r"\\nas\partage\x"));
        // a search's result is named by its whole path; an archive's member named `C:` is not
        assert_eq!(join(&p(r"<résultats 1>"), r"D:\a\b.pdf"), p(r"D:\a\b.pdf"));
        assert_eq!(join(&p(r"D:\x.zip"), "C:"), p(r"D:\x.zip\C:"));
    }

    #[test]
    fn what_is_below_a_path() {
        let below = |a: &str, b: &str| below(&p(a), &p(b));
        assert_eq!(
            below(r"E:\a.zip", r"E:\A.ZIP\Photos\x").as_deref(),
            Some("Photos/x")
        );
        assert_eq!(below(r"E:\a.zip", r"e:\a.zip").as_deref(), Some(""));
        assert_eq!(below(r"E:\a.zip", r"E:\a.zip2\x"), None);
        assert_eq!(below(r"E:\a.zip", r"E:\"), None);
        assert_eq!(below(r"E:\a.zip", r"D:\a.zip\x"), None);
    }

    #[test]
    fn breadcrumb_segments() {
        let names = |s: &str| {
            breadcrumb(&p(s))
                .into_iter()
                .map(|g| (g.name, g.path.to_string_lossy().into_owned()))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            names(r"D:\Projets\berth"),
            vec![
                ("D:".into(), r"D:\".into()),
                ("Projets".into(), r"D:\Projets".into()),
                ("berth".into(), r"D:\Projets\berth".into())
            ]
        );
        assert_eq!(names(r"D:\"), vec![("D:".into(), r"D:\".into())]);
        assert_eq!(
            names(r"\\nas\partage\x"),
            vec![
                (r"\\nas\partage".into(), r"\\nas\partage".into()),
                ("x".into(), r"\\nas\partage\x".into())
            ]
        );
    }

    #[test]
    fn drive_and_path_line() {
        assert_eq!(drive_label(&p(r"D:\Projets\berth")), "D:");
        assert_eq!(drive_label(&p(r"\\nas\partage\x")), r"\\nas\partage");
        assert_eq!(star_path(&p(r"D:\Projets\berth")), r"D:\Projets\berth\*.*");
        assert_eq!(star_path(&p(r"D:\")), r"D:\*.*");
        assert_eq!(star_path(&p(r"\\nas\partage")), r"\\nas\partage\*.*");
    }

    #[test]
    fn wsl_has_one_name() {
        for (given, one) in [
            (r"\\wsl$\Ubuntu\home", r"\\wsl.localhost\Ubuntu\home"),
            (r"\\WSL$\Ubuntu", r"\\wsl.localhost\Ubuntu"),
            (r"\\wsl.localhost\Ubuntu", r"\\wsl.localhost\Ubuntu"),
            (r"\\wsl$x\a", r"\\wsl$x\a"),
            (r"C:\été", r"C:\été"),
        ] {
            assert_eq!(one_wsl(p(given)), p(one));
        }
    }

    #[test]
    fn the_same_folder_without_case() {
        assert!(same(&p(r"D:\Projets"), &p(r"d:\projets\")));
        assert!(same(&p(r"\\NAS\Partage"), &p(r"\\nas\partage")));
        assert!(!same(&p(r"D:\Projets"), &p(r"D:\Projets\berth")));
        assert!(same(&p(r"C:\Été"), &p(r"c:\été")));
    }

    #[test]
    fn a_remote_path_takes_slashes_and_keeps_its_case() {
        let www = p("<sftp c1>/var/www");
        assert_eq!(join(&www, "index.html"), p("<sftp c1>/var/www/index.html"));
        assert_eq!(join(&p("<sftp c1>/"), "var"), p("<sftp c1>/var"));
        assert_eq!(join(&p("<sftp c1>/var/"), "www"), www);
        assert_eq!(parent(&www), Some(p("<sftp c1>/var")));
        assert_eq!(parent(&p("<sftp c1>/var")), Some(p("<sftp c1>/")));
        assert_eq!(parent(&p("<sftp c1>/")), None);
        assert_eq!(file_name(&www), Some("www"));
        assert_eq!(file_name(&p("<sftp c1>/var/www/")), Some("www"));
        assert_eq!(file_name(&p("<sftp c1>/")), None);
        assert_eq!(
            file_name(&p("<s3 t2>/photos/Noël été.jpg")),
            Some("Noël été.jpg")
        );
        assert!(!same(&p("<sftp c1>/var/A.txt"), &p("<sftp c1>/var/a.txt")));
        assert!(same(&p("<sftp c1>/var/www/"), &www));
        assert!(!same(&www, &p("<sftp c2>/var/www")));
        assert_ne!(key(&p("<sftp c1>/A")), key(&p("<sftp c1>/a")));
        assert_eq!(key(&p("<sftp c1>/var/")), key(&p("<sftp c1>/var")));
    }

    #[test]
    fn windows_and_share_paths_are_as_they_were() {
        assert_eq!(join(&p(r"D:\Projets"), "berth"), p(r"D:\Projets\berth"));
        assert_eq!(join(&p(r"D:\"), "x"), p(r"D:\x"));
        assert_eq!(
            join(&p(r"\\nas\partage"), "a.txt"),
            p(r"\\nas\partage\a.txt")
        );
        assert_eq!(
            parent(&p(r"\\nas\partage\photos")),
            Some(p(r"\\nas\partage"))
        );
        assert_eq!(parent(&p(r"\\nas\partage")), None);
        assert_eq!(parent(&p(r"D:\")), None);
        assert_eq!(file_name(&p(r"\\nas\partage\photos")), Some("photos"));
        assert_eq!(file_name(&p(r"\\nas\partage")), None);
        assert_eq!(file_name(&p(r"D:\Projets\berth")), Some("berth"));
        assert!(same(&p(r"\\NAS\Partage\A.txt"), &p(r"\\nas\partage\a.txt")));
        assert_eq!(key(&p(r"D:\Projets")), key(&p(r"d:\projets")));
        // (a search's whole path given for a name stays whole)
        assert_eq!(join(&p(r"D:\x"), r"E:\y\z.txt"), p(r"E:\y\z.txt"));
    }
}
