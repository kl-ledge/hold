//! The journal of the copies to a server (sources distantes, PR 7): « Noms temporaires » and
//! « Coupure pendant la publication » of the spec.
//!
//! Each copy writes `remote-<copie>.json` in the folder the app gives: for each file under way,
//! its connection, folder and name, its temporary name, the name its old one goes aside under,
//! the hash of its source and the step about to be sent. A name is noted **before** it is
//! written, a step before it is sent; the file is written beside then put in place in one go. At
//! the reconnection, [`reconcile`] settles what a cut left, before any other action on those
//! files. No secret is ever in it: names and hashes only.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use hold_core::remote::{ConnectionId, RemoteLocation};
use serde_json::{Value, json};

use crate::remote::Session;
use crate::remote_ops::join;

/// The step of a file's publication about to be sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Stage {
    /// Its temporary copy is being written: nothing is published.
    Sending,
    /// Its old file is being renamed aside.
    Aside,
    /// Its temporary copy is being renamed to its name.
    Publishing,
    /// It is being written under its name in one go, on a server that publishes in place (S3):
    /// no temporary copy, no old file aside.
    InPlace,
}

impl Stage {
    fn word(self) -> &'static str {
        match self {
            Stage::Sending => "envoi",
            Stage::Aside => "mise de côté",
            Stage::Publishing => "publication",
            Stage::InPlace => "publication en place",
        }
    }

    fn of(word: &str) -> Option<Self> {
        [
            Stage::Sending,
            Stage::Aside,
            Stage::Publishing,
            Stage::InPlace,
        ]
        .into_iter()
        .find(|s| s.word() == word)
    }
}

/// A file under way.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Step {
    pub connection: ConnectionId,
    /// Its folder on the server.
    pub folder: String,
    pub name: String,
    /// Its temporary copy's path on the server.
    pub temp: String,
    /// Where its old file goes aside, when it replaces one.
    pub aside: Option<String>,
    /// The SHA-256 of its source, when known.
    pub hash: Option<[u8; 32]>,
    pub stage: Stage,
    /// Published in place over a file: that file's ETag, as seen before the write.
    pub old_etag: Option<String>,
}

fn hex(hash: &[u8; 32]) -> String {
    hash.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(text: &str) -> Option<[u8; 32]> {
    let mut out = [0u8; 32];
    if text.len() != 64 {
        return None;
    }
    for (i, b) in out.iter_mut().enumerate() {
        *b = u8::from_str_radix(text.get(i * 2..i * 2 + 2)?, 16).ok()?;
    }
    Some(out)
}

impl Step {
    fn to_json(&self) -> Value {
        json!({
            "connexion": self.connection.to_string(),
            "dossier": self.folder,
            "nom": self.name,
            "temporaire": self.temp,
            "ancien": self.aside,
            "hachage": self.hash.as_ref().map(hex),
            "étape": self.stage.word(),
            "etagAncien": self.old_etag,
        })
    }

    fn from_json(v: &Value) -> Option<Self> {
        let text = |k: &str| v.get(k)?.as_str().map(str::to_string);
        Some(Self {
            connection: ConnectionId::parse(&text("connexion")?)?,
            folder: text("dossier")?,
            name: text("nom")?,
            temp: text("temporaire")?,
            aside: text("ancien"),
            hash: text("hachage").and_then(|h| unhex(&h)),
            stage: Stage::of(&text("étape")?)?,
            old_etag: text("etagAncien"),
        })
    }
}

/// One copy's journal; without a folder, it keeps nothing (the tests, or no folder known).
pub(crate) struct Journal {
    file: Option<PathBuf>,
    steps: Vec<Step>,
}

impl Journal {
    /// The journal of the copy `copy`, in `dir`.
    pub fn new(dir: Option<&Path>, copy: &str) -> Self {
        Self {
            file: dir.map(|d| d.join(format!("remote-{copy}.json"))),
            steps: Vec::new(),
        }
    }

    /// Notes `step` (replacing the one of the same file), on the disk, before it is done.
    ///
    /// # Errors
    ///
    /// The journal could not be written: the step is not to be done.
    pub fn note(&mut self, step: Step) -> io::Result<()> {
        let same = |s: &Step| {
            s.connection == step.connection && s.folder == step.folder && s.name == step.name
        };
        match self.steps.iter_mut().find(|s| same(s)) {
            Some(s) => *s = step,
            None => self.steps.push(step),
        }
        self.write()
    }

    /// The file `name` of `folder` is settled: it leaves the journal.
    pub fn done(&mut self, connection: ConnectionId, folder: &str, name: &str) {
        self.steps
            .retain(|s| !(s.connection == connection && s.folder == folder && s.name == name));
        let _ = self.write();
    }

    fn write(&self) -> io::Result<()> {
        let Some(file) = &self.file else {
            return Ok(());
        };
        if self.steps.is_empty() {
            return match fs::remove_file(file) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            };
        }
        write_all(file, &self.steps)
    }
}

/// Writes `steps` to `file`: beside it, then put in its place in one go.
fn write_all(file: &Path, steps: &[Step]) -> io::Result<()> {
    let all = Value::Array(steps.iter().map(Step::to_json).collect());
    let beside = file.with_extension("json.new");
    fs::write(&beside, serde_json::to_vec_pretty(&all)?)?;
    fs::rename(&beside, file)
}

/// What a cut publication was found to be, at the reconnection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reconciled {
    /// It took place: the new file is in place, its hash that of its source (« remplacé
    /// (confirmé après la coupure) »); its old one, if any, stays aside.
    Published {
        /// The file.
        path: PathBuf,
        /// Its old one, kept aside.
        old: Option<PathBuf>,
    },
    /// It surely did not: the old file is under its name again; the temporary copy, if left,
    /// is offered for deletion (« Supprimer le fichier temporaire »).
    NotPublished {
        /// The file.
        path: PathBuf,
        /// Hold's temporary copy, left on the server.
        temp: Option<PathBuf>,
    },
    /// Hold cannot tell: nothing is deleted, and Hold's files beside it are kept.
    Unknown {
        /// The file.
        path: PathBuf,
        /// Hold's files beside it (`.<nom>.hold-…`).
        kept: Vec<PathBuf>,
    },
}

/// Settles what the journals of `dir` left on `connection`'s server, through `session`, and
/// takes what it settled out of them. A step the server does not answer for stays.
pub fn reconcile(dir: &Path, at: &RemoteLocation, session: &dyn Session) -> Vec<Reconciled> {
    let mut found = Vec::new();
    let Ok(entries) = fs::read_dir(dir) else {
        return found;
    };
    for entry in entries.flatten() {
        let file = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if !(name.starts_with("remote-") && name.ends_with(".json")) {
            continue;
        }
        // (a journal that cannot be read is kept, never guessed at)
        let Some(steps) = fs::read(&file)
            .ok()
            .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
            .and_then(|v| {
                v.as_array()
                    .map(|a| a.iter().map(Step::from_json).collect())
            })
            .and_then(|s: Option<Vec<Step>>| s)
        else {
            continue;
        };
        let mut left = Vec::new();
        for step in steps {
            if step.connection != at.connection {
                left.push(step);
                continue;
            }
            match settle(&step, at, session) {
                Some(r) => found.push(r),
                None => left.push(step),
            }
        }
        let _ = if left.is_empty() {
            fs::remove_file(&file)
        } else {
            write_all(&file, &left)
        };
    }
    found
}

/// What `step` left, and the old file put back where it surely was not replaced; `None` when the
/// server does not answer.
fn settle(step: &Step, at: &RemoteLocation, session: &dyn Session) -> Option<Reconciled> {
    let here = |p: &str| {
        RemoteLocation {
            path: p.to_string(),
            ..at.clone()
        }
        .to_path()
        .unwrap_or_else(|| PathBuf::from(p))
    };
    let target = join(&step.folder, &step.name);
    let path = here(&target);
    let final_there = session.stat(&target).ok()?;
    let temp_there = session.stat(&step.temp).ok()?.is_some();
    let aside_there = match &step.aside {
        Some(a) => session.stat(a).ok()?.is_some(),
        None => false,
    };
    let kept = || {
        let mut kept = Vec::new();
        if aside_there {
            kept.extend(step.aside.as_deref().map(here));
        }
        if temp_there {
            kept.push(here(&step.temp));
        }
        kept
    };
    let not_published = |temp_there: bool| Reconciled::NotPublished {
        path: path.clone(),
        temp: temp_there.then(|| here(&step.temp)),
    };
    match step.stage {
        Stage::InPlace => settle_in_place(step, &target, path, session),
        Stage::Sending => Some(not_published(temp_there)),
        Stage::Aside => match (final_there.is_some(), aside_there) {
            // (the old one went aside: it is put back, the new one never being published)
            (false, true) => {
                let aside = step.aside.as_deref()?;
                match session.rename(aside, &target) {
                    Ok(()) => Some(not_published(temp_there)),
                    Err(_) => Some(Reconciled::Unknown { path, kept: kept() }),
                }
            }
            (_, false) => Some(not_published(temp_there)),
            (true, true) => Some(Reconciled::Unknown { path, kept: kept() }),
        },
        Stage::Publishing => {
            let published = final_there.is_some_and(|f| {
                step.hash.is_some() && session.check_file(&target, f.size) == step.hash
            });
            if published {
                Some(Reconciled::Published {
                    path,
                    old: if aside_there {
                        step.aside.as_deref().map(here)
                    } else {
                        None
                    },
                })
            } else {
                Some(Reconciled::Unknown { path, kept: kept() })
            }
        }
    }
}

#[cfg(test)]
#[path = "remote_journal_tests.rs"]
mod tests;

/// What a publication in place (S3) cut left (spec, « Reconnexion, S3 sans conditions »): the
/// object read again, compared with the old one noted and the new one sent. `None` when the server
/// does not answer.
fn settle_in_place(
    step: &Step,
    target: &str,
    path: PathBuf,
    session: &dyn Session,
) -> Option<Reconciled> {
    let now = session.tag(target).ok()?;
    let not_published = Reconciled::NotPublished {
        path: path.clone(),
        temp: None,
    };
    match now {
        // (the old one still there, or nothing where nothing was)
        Some((_, etag)) if step.old_etag.as_ref() == Some(&etag) => Some(not_published),
        None if step.old_etag.is_none() => Some(not_published),
        Some((f, _)) if step.hash.is_some() && session.check_file(target, f.size) == step.hash => {
            Some(Reconciled::Published { path, old: None })
        }
        // (neither the old one nor the new one, or unreadable: nothing republished nor deleted)
        _ => Some(Reconciled::Unknown {
            path,
            kept: Vec::new(),
        }),
    }
}
