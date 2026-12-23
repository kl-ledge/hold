//! rustyfiles' functions as its tests call them, over Hold's.

use std::collections::HashMap;

use super::*;
use crate::{Entry, Extract, Secret, Stats, Table, Watcher};

#[derive(Clone, Default)]
pub(crate) struct Options {
    pub password: Option<String>,
    pub only: Vec<String>,
}

impl Options {
    fn secret(&self) -> Option<Secret> {
        self.password.as_deref().map(Secret::new)
    }
}

type Cancelled<'a> = &'a (dyn Fn() -> bool + Sync);

struct Follow<'a>(Cancelled<'a>, std::sync::Mutex<Vec<Progress>>);

impl Watcher for Follow<'_> {
    fn check(&self) -> Result<()> {
        match (self.0)() {
            true => Err(ArchiveError::Cancelled),
            false => Ok(()),
        }
    }
    fn progress(&self, done_bytes: u64, total_bytes: u64) {
        self.1.lock().unwrap().push(Progress {
            done_bytes,
            total_bytes,
            ..Default::default()
        });
    }
    fn replacing(&self, old: &Path) -> std::io::Result<()> {
        panic!("{old:?} is not to be replaced")
    }
    fn wrote(&self, _: &Path, _: &Path) {}
}

pub(crate) fn extract(
    archive: &Path,
    dest: &Path,
    progress: &mut dyn FnMut(Progress),
    cancelled: Cancelled,
) -> Result<Stats> {
    extract_with(archive, dest, &Options::default(), progress, cancelled)
}

/// The first member that failed is the error, as upstream stops there.
pub(crate) fn extract_with(
    archive: &Path,
    dest: &Path,
    opts: &Options,
    progress: &mut dyn FnMut(Progress),
    cancelled: Cancelled,
) -> Result<Stats> {
    let password = opts.secret();
    let table = Table::read(archive, password.as_ref(), &|| false)?;
    if !dest.is_file() {
        crate::fs::create_dir_all(dest).unwrap();
    }
    let only: Vec<String> = opts.only.iter().map(|o| o.replace('\\', "/")).collect();
    let x = Extract {
        file: archive,
        only: &only,
        strip: "",
        dest,
        taken: &HashMap::new(),
        password: password.as_ref(),
        keep_free: 0,
        anyway: false,
    };
    let follow = Follow(cancelled, Default::default());
    let stats = crate::extract(&x, &table, &follow)?;
    follow
        .1
        .into_inner()
        .unwrap()
        .into_iter()
        .for_each(progress);
    match stats.failed.first() {
        Some(f) => Err(ArchiveError::Damaged(Some(f.name.clone()))),
        None => Ok(stats),
    }
}

pub(crate) fn list(archive: &Path) -> Result<Vec<Entry>> {
    list_with(archive, &Options::default())
}

/// The members that show, in the archive's order.
pub(crate) fn list_with(archive: &Path, opts: &Options) -> Result<Vec<Entry>> {
    let table = Table::read(archive, opts.secret().as_ref(), &|| false)?;
    let mut all = Vec::new();
    for i in 0..table.members.len() {
        let Some(path) = table.path_of(i).filter(|p| !p.is_empty()) else {
            continue;
        };
        let above = path.rsplit_once('/').map_or("", |(above, _)| above);
        let mut beside = table.children(above).unwrap().into_iter();
        all.push(beside.find(|e| e.path == path).unwrap());
    }
    Ok(all)
}

pub(crate) fn check_password(archive: &Path, opts: &Options) -> Result<()> {
    crate::check_password(archive, &opts.secret().unwrap_or(Secret::new("")))
}

pub(crate) fn sanitize(name: &str) -> Result<Option<PathBuf>> {
    let parts = crate::names_on_disk::parts(name).ok_or(ArchiveError::DangerousName)?;
    let parts = parts.into_iter().map(crate::names_on_disk::on_disk);
    Ok(Some(parts.collect::<PathBuf>()).filter(|p| !p.as_os_str().is_empty()))
}
