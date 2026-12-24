//! The requests through the real engine, in a folder of the test's own in the temp folder. Nothing
//! here goes to the recycle bin.

use super::*;
use crate::archives::{ArchiveDirs, Tables};
use crate::temp::TempDir;
use crate::windows::{WinDirs, WinOps};

struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn copied_renamed_moved_then_undone() {
    let root = std::env::temp_dir().join(format!("hold-agents-real-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let root = Scratch(root);
    let at = |inner: &str| root.0.join(inner);
    let text = |inner: &str| at(inner).to_string_lossy().into_owned();
    for dir in ["de/sous", "vers", "loin"] {
        std::fs::create_dir_all(at(dir)).unwrap();
    }
    std::fs::write(at(r"de\a.txt"), "un").unwrap();
    std::fs::write(at(r"de\sous\b.txt"), "deux").unwrap();

    let tables = Tables::new();
    let ops = Arc::new(WinOps::new(tables.clone(), TempDir::new(at("temp"), 0, 0)));
    let fake = Arc::new(Fake::default());
    let dirs = Arc::new(ArchiveDirs::new(Arc::new(WinDirs), tables));
    let hub = Hub::new(
        Core::new(Settings::default(), root.0.clone(), Env::plain()),
        dirs.clone(),
        Arc::new(App),
        HubConfig {
            settings: None,
            trace: false,
            started: Instant::now(),
            frame: FRAME,
            icons: None,
            archives: None,
            sizes: fake.clone(),
            watch: None,
            ops: Some(ops.clone()),
            clipboard: None,
            menus: None,
            previews: None,
            kept_sizes: None,
            search: None,
            facts: None,
            finder: None,
            berth: None,
        },
    );
    let sources = AgentSources {
        dirs,
        index: fake.clone(),
        find: fake,
        ops,
        front: Arc::new(|| {}),
    };
    let agents = Agents::new(hub.handle(), sources);
    let (replies, mut asks) = wire_to(&agents);
    let hello = Hello {
        protocol: PROTOCOL,
        client: "claude-code".into(),
    };
    write_frame(&mut asks, &hello).unwrap();
    let mut agent = Client::new(replies, asks);
    assert!(matches!(agent.welcome(), Some(Welcome::Ready { .. })));
    let mut done = |body: Request| {
        let (id, _) = agent.started(body);
        let op = agent.operation(id, 60);
        assert_eq!(op.state, AgentOpState::Done, "{op:?}");
        (id, op.results)
    };
    let read = |inner: &str| std::fs::read_to_string(at(inner)).ok();

    let (sources, folder) = (vec![text(r"de\a.txt"), text(r"de\sous")], text("vers"));
    let on_conflict = OnClash::Ask;
    let (_, made) = done(Request::Copy {
        sources,
        folder,
        on_conflict,
    });
    assert_eq!(made.len(), 2, "{made:?}");
    assert_eq!(read(r"vers\a.txt").as_deref(), Some("un"));
    assert_eq!(read(r"vers\sous\b.txt").as_deref(), Some("deux"));

    let (_, made) = done(Request::Rename {
        path: text(r"vers\a.txt"),
        name: "A.txt".into(),
    });
    assert_eq!(made, [text(r"vers\A.txt")]);
    let (path, name) = (text(r"vers\A.txt"), "c.txt".into());
    done(Request::Rename { path, name });
    assert_eq!(read(r"vers\c.txt").as_deref(), Some("un"));

    let (moved, made) = done(Request::Move {
        sources: vec![text(r"vers\c.txt"), text(r"vers\sous")],
        folder: text("loin"),
        on_conflict,
    });
    assert_eq!(made.len(), 2, "{made:?}");
    assert_eq!(read(r"loin\sous\b.txt").as_deref(), Some("deux"));
    assert!(!at(r"vers\c.txt").exists() && !at(r"vers\sous").exists());

    done(Request::Undo { id: moved });
    assert_eq!(read(r"vers\c.txt").as_deref(), Some("un"));
    assert_eq!(read(r"vers\sous\b.txt").as_deref(), Some("deux"));
    assert!(!at(r"loin\c.txt").exists() && !at(r"loin\sous").exists());

    // packed, then one file taken out of the archive
    let archive = text(r"loin\tout.zip");
    done(Request::Compress {
        sources: vec![text(r"vers\sous")],
        archive: archive.clone(),
    });
    done(Request::Copy {
        sources: vec![format!(r"{archive}\sous\b.txt")],
        folder: text("loin"),
        on_conflict,
    });
    assert_eq!(read(r"loin\b.txt").as_deref(), Some("deux"));

    // what is not there, a name taken, a file or an archive as a folder: nothing starts
    for body in [
        Request::Recycle {
            paths: vec![text(r"de\parti.txt")],
        },
        Request::Rename {
            path: text(r"vers\c.txt"),
            name: "SOUS".into(),
        },
        Request::CreateFolder {
            path: format!(r"{archive}\neuf"),
        },
        Request::CreateFolder {
            path: text(r"vers\c.txt\neuf"),
        },
    ] {
        agent.refused(body);
    }
}
