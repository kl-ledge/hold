//! The path typed in the path line (Ctrl L): drive letters, environment variables, UNC paths,
//! a file's path, and what is refused. The file system is played by hand: a listing of a file's
//! path fails with [`ListError::NotADirectory`], as `hold-win` says it.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use super::tests::{Feed, dir, file, names, tab_view, under_cursor};
use super::*;
use crate::keymap::Action;
use crate::listing::ListError;
use crate::settings::Settings;

/// Environment variables by name, without case, as Windows reads them.
struct FakeVars(HashMap<String, String>);

impl ExpandVars for FakeVars {
    fn expand(&self, text: &str) -> String {
        let mut out = text.to_string();
        for (name, value) in &self.0 {
            let lower = out.to_lowercase();
            if let Some(at) = lower.find(&format!("%{}%", name.to_lowercase())) {
                out.replace_range(at..at + name.len() + 2, value);
            }
        }
        out
    }
}

/// A state on `D:\Projets`, listed, with `%APPDATA%` and `%USERPROFILE%` set.
fn projets() -> Core {
    let vars = FakeVars(HashMap::from([
        ("APPDATA".into(), r"C:\Users\moi\AppData\Roaming".into()),
        ("USERPROFILE".into(), r"C:\Users\moi".into()),
    ]));
    let env = Env {
        vars: Arc::new(vars),
        ..Env::plain()
    };
    let mut core = Core::new(Settings::default(), PathBuf::from(r"D:\Projets"), env);
    let mut feed = Feed::of(&core.start());
    feed.batch(&mut core, vec![dir("berth"), file("a.txt", 3)], true);
    core
}

/// Types `text` in the path line of the active tab and presses Enter.
fn typed(core: &mut Core, text: &str) -> Effects {
    core.act(Action::EditPath, 10, 1);
    let tab = tab_view(core).id;
    core.navigate(tab, text)
}

#[test]
fn a_drive_letter_opens_its_root() {
    let mut core = projets();
    let feed = Feed::of(&typed(&mut core, "d:"));
    assert_eq!(feed.job.dir, PathBuf::from(r"D:\"));
    let feed = Feed::of(&typed(&mut core, "c:"));
    assert_eq!(feed.job.dir, PathBuf::from(r"C:\"));
    assert_eq!(tab_view(&core).path, r"C:\");
}

#[test]
fn environment_variables_are_expanded() {
    let mut core = projets();
    let feed = Feed::of(&typed(&mut core, r"%APPDATA%\Hold"));
    assert_eq!(
        feed.job.dir,
        PathBuf::from(r"C:\Users\moi\AppData\Roaming\Hold")
    );
    let feed = Feed::of(&typed(&mut core, "%userprofile%"));
    assert_eq!(feed.job.dir, PathBuf::from(r"C:\Users\moi"));
}

#[test]
fn an_unknown_variable_is_not_a_path() {
    let mut core = projets();
    let fx = typed(&mut core, r"%NULLE_PART%\x");
    assert!(fx.list.is_empty());
    assert_eq!(
        tab_view(&core).alert.map(|a| a.text()),
        Some(r"Ce chemin n'est pas valide : %NULLE_PART%\x".into())
    );
}

#[test]
fn a_unc_path_is_listed() {
    let mut core = projets();
    let feed = Feed::of(&typed(&mut core, r"\\nas\partage"));
    assert_eq!(feed.job.dir, PathBuf::from(r"\\nas\partage"));
    let feed = Feed::of(&typed(&mut core, r"\\nas\partage\photos\"));
    assert_eq!(feed.job.dir, PathBuf::from(r"\\nas\partage\photos"));
}

#[test]
fn a_file_s_path_opens_its_folder_with_the_cursor_on_it() {
    let mut core = projets();
    let feed = Feed::of(&typed(&mut core, r"D:\Docs\rapport.pdf"));
    let fx = feed.fail(&mut core, ListError::NotADirectory);
    let mut folder = Feed::of(&fx);
    assert_eq!(folder.job.dir, PathBuf::from(r"D:\Docs"));
    let v = tab_view(&core);
    assert_eq!(v.path, r"D:\Docs");
    assert_eq!(v.alert, None);
    // the cursor waits for the file, even if it comes in a later batch
    folder.batch(&mut core, vec![file("a.txt", 1)], false);
    folder.batch(&mut core, vec![file("rapport.pdf", 1), dir("sous")], true);
    assert_eq!(under_cursor(&core), "rapport.pdf");
    // Back goes to the folder before, not to the file
    core.act(Action::Back, 10, 1);
    assert_eq!(tab_view(&core).path, r"D:\Projets");
    assert!(tab_view(&core).can_forward);
}

#[test]
fn a_file_in_the_folder_shown_puts_the_cursor_on_it() {
    let mut core = projets();
    let feed = Feed::of(&typed(&mut core, r"D:\Projets\a.txt"));
    let mut again = Feed::of(&feed.fail(&mut core, ListError::NotADirectory));
    again.batch(&mut core, vec![dir("berth"), file("a.txt", 3)], true);
    assert_eq!(tab_view(&core).path, r"D:\Projets");
    assert_eq!(under_cursor(&core), "a.txt");
    assert!(
        !tab_view(&core).can_back,
        "the folder is not twice in the history"
    );
    assert_eq!(names(&core), ["..", "berth", "a.txt"]);
}

#[test]
fn a_relative_path_is_refused() {
    for text in ["Projets", r"..\x", r"d:relatif", r"\sans-lecteur"] {
        let mut core = projets();
        let fx = typed(&mut core, text);
        assert!(fx.list.is_empty(), "{text}");
        let v = tab_view(&core);
        assert_eq!(v.path, r"D:\Projets");
        assert!(!v.editing, "the field closes");
        assert_eq!(
            v.alert.map(|a| a.text()),
            Some(format!("Ce chemin n'est pas valide : {text}"))
        );
    }
}

#[test]
fn escape_gives_the_path_line_back_without_going_anywhere() {
    let mut core = projets();
    core.act(Action::EditPath, 10, 1);
    assert!(tab_view(&core).editing);
    let tab = tab_view(&core).id;
    let fx = core.cancel_edit(tab);
    assert!(fx.is_empty());
    let v = tab_view(&core);
    assert!(!v.editing);
    assert_eq!(v.path, r"D:\Projets");
    assert_eq!(v.alert, None);
}
