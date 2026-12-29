//! What agents have done: each request is checked whole on its thread, against the disk too, before
//! anything starts; then the operation goes in the person's queue
//! ([`Core::agent_start`](hold_core::state::Core::agent_start)). A refusal names what it is about,
//! its path between « » ([`check::quoted`]). `hold-mcp` is not trusted: a path is read again here.

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use hold_core::agents::protocol::{OnClash, OperationReply, Reply, Request};
use hold_core::archive::{ArchiveFault, ArchivePlace, Place, opens_on_enter};
use hold_core::entry::Entry;
use hold_core::listing::ListError;
use hold_core::messages::{self, AGENT_PLACE_GONE};
use hold_core::open_request::OpenRequest;
use hold_core::ops::check::{self, quoted};
use hold_core::ops::dest::{self, DestRefusal};
use hold_core::ops::names::{self, NameRefusal};
use hold_core::ops::pack::PackFormat;
use hold_core::ops::touched::Touched;
use hold_core::ops::{Member, Mode, OnConflict, OpId, Source, Work};
use hold_core::path;
use hold_core::state::{AgentId, AgentOp, AgentOpState, Core, Effects, Env, ToDelete};

use super::read::{Answer, CLOSING, STOPPED, absolute, open};
use super::session::Session;
use crate::finder::is_online_only;
use crate::lister::BATCH;
use crate::ops::{BinRefusal, OpSource};

/// The most items of a request.
pub(super) const MOST: usize = 10_000;

/// The most items of a permanent deletion: the person is shown them all.
const MOST_DELETED: usize = 1000;

/// How many refused items a message names.
pub(super) const NAMED: usize = 10;

/// Answers a request that acts, but for [`Request::Operation`], which may wait: the session's.
pub(super) fn answer(session: &Session, env: &Env, request: Request) -> Answer {
    // (an operation started now would hold up the end)
    if session.agents.hub.quitting() {
        return Err(CLOSING.into());
    }
    let asked = Asked::new(session, env);
    match request {
        Request::Copy {
            sources,
            folder,
            on_conflict,
        } => copy(asked, &sources, &folder, on_conflict),
        Request::Move {
            sources,
            folder,
            on_conflict,
        } => move_(asked, &sources, &folder, on_conflict),
        Request::Rename { path, name } => rename(asked, &path, &name),
        Request::RenameMany {
            folder,
            names,
            preview,
        } => super::renames::rename_many(asked, &folder, names, preview),
        Request::CreateFolder { path } => create_folder(asked, &path),
        Request::Compress { sources, archive } => compress(asked, &sources, &archive),
        Request::Extract {
            archives,
            folder,
            on_conflict,
        } => extract(asked, &archives, &folder, on_conflict),
        Request::TestArchive { archive } => test(asked, archive),
        Request::Tags {
            paths,
            under,
            colors,
            offset,
            max,
        } => super::tags::tagged(asked, (&paths, under.as_deref(), colors), offset, max),
        Request::ChangeTags { paths, add, remove } => {
            super::tags::change(asked, &paths, add, remove)
        }
        Request::Recycle { paths } => recycle(asked, &paths),
        Request::DeletePermanently { paths } => delete_permanently(asked, &paths),
        Request::Cancel { id } => {
            let agent = agent(session)?;
            let cancel = move |core: &mut Core| match core.agent_cancel(Some(agent), id) {
                Ok(fx) => (Ok(Reply::Done), fx),
                Err(why) => (Err(why), Effects::default()),
            };
            session.agents.hub.intent_wait(cancel).ok_or(CLOSING)?
        }
        Request::Undo { id } => {
            let agent = agent(session)?;
            asked.goes_on()?;
            let undo = move |core: &mut Core| match core.agent_undo(Some(agent), id) {
                Ok((id, fx)) => {
                    let undoable = false;
                    (Ok(Reply::Started { id, undoable }), fx)
                }
                Err(why) => (Err(why), Effects::default()),
            };
            session.agents.hub.intent_wait(undo).ok_or(CLOSING)?
        }
        Request::ShowOperation { id } => show(&asked, id),
        Request::Operation { id, .. } => operation(session, id).map(Reply::Operation),
        // (`read` answers them)
        Request::Status
        | Request::ListFolder { .. }
        | Request::SearchNames { .. }
        | Request::SearchFiles { .. }
        | Request::FolderSizes { .. }
        | Request::Compare { .. }
        | Request::Sync { .. }
        | Request::Duplicates { .. }
        | Request::Lookup { .. }
        | Request::StopLookup { .. }
        | Request::Show { .. } => Err(super::session::BROKEN.into()),
    }
}

pub(super) fn agent(session: &Session) -> Result<AgentId, String> {
    session.agent.ok_or_else(|| CLOSING.into())
}

/// Operation `id` of the session's agent; that of another agent is unknown, as one forgotten.
fn its_op(session: &Session, id: OpId) -> Result<AgentOp, String> {
    let agent = agent(session)?;
    let read = |core: &Core| core.agent_op(id).filter(|op| op.agent == agent);
    let op = session.agents.hub.read(read).ok_or(CLOSING)?;
    op.ok_or_else(|| messages::AGENT_OP_UNKNOWN.into())
}

/// Where operation `id` of the session's agent stands.
pub(super) fn operation(session: &Session, id: OpId) -> Result<OperationReply, String> {
    if session.agents.hub.quitting() {
        return Err(CLOSING.into());
    }
    #[cfg(test)]
    if session
        .agents
        .breaks
        .load(std::sync::atomic::Ordering::SeqCst)
    {
        panic!("on purpose");
    }
    let op = its_op(session, id)?;
    let results = op.results.iter();
    Ok(OperationReply {
        id,
        state: op.state,
        percent: op.percent,
        undoable: op.undoable,
        undone: op.undone,
        results: results.map(|p| p.to_string_lossy().into_owned()).collect(),
        results_total: op.results_total as u32,
        errors: op.errors,
        errors_total: op.errors_total as u32,
        left_out: Box::new(op.left_out),
        tested: op.tested,
    })
}

/// Whether an operation goes on by itself: what a wait waits for has not come.
pub(super) fn goes_on(now: &Result<OperationReply, String>) -> bool {
    let state = now.as_ref().map(|op| op.state);
    matches!(state, Ok(AgentOpState::Waiting | AgentOpState::Running))
}

/// Shows what operation `id` made, or the folder it is about.
fn show(asked: &Asked, id: OpId) -> Answer {
    let ops = &asked.session.agents.sources.ops;
    let op = its_op(asked.session, id)?;
    let made = op.results.into_iter().next();
    let request = still_there(ops.as_ref(), made, op.place);
    open(asked.session, request.ok_or(AGENT_PLACE_GONE)?)
}

/// What shows an operation: what it `made` first, or else the folder it worked in; `None` once
/// both are gone. Reads the disk.
pub(crate) fn still_there(
    ops: &dyn OpSource,
    made: Option<PathBuf>,
    place: Option<PathBuf>,
) -> Option<OpenRequest> {
    if let Some(path) = made.filter(|p| ops.look(p).is_ok()) {
        return Some(OpenRequest::Select(path.to_string_lossy().into_owned()));
    }
    let place = place.filter(|p| ops.look(p).is_ok_and(|l| l.is_dir))?;
    Some(OpenRequest::Folder(place.to_string_lossy().into_owned()))
}

fn rule(on_conflict: OnClash) -> OnConflict {
    match on_conflict {
        OnClash::Ask => OnConflict::Ask,
        OnClash::Skip => OnConflict::Skip,
        OnClash::KeepBoth => OnConflict::KeepBoth,
    }
}

fn copy(mut asked: Asked, sources: &[String], folder: &str, on_conflict: OnClash) -> Answer {
    let given = items(sources, MOST)?;
    let folder = asked.folder(folder)?;
    let found = asked.find_all(given)?;
    let undoable = asked.bin_at(&folder);
    let work = match all_members(&found) {
        Some((place, members)) => {
            let (archive, base) = (place.file.clone(), place.inner.clone());
            check::extract(archive, members, base, folder, rule(on_conflict))?
        }
        None => {
            let sources = on_disk(
                found,
                "Copiez en une fois soit des éléments du disque, soit des éléments d'un même dossier d'une même archive.",
            )?;
            asked.transfer(sources, folder, Mode::Copy, on_conflict)?
        }
    };
    asked.start(work, undoable)
}

fn move_(mut asked: Asked, sources: &[String], folder: &str, on_conflict: OnClash) -> Answer {
    let given = items(sources, MOST)?;
    let folder = asked.folder(folder)?;
    let sources = asked.all_on_disk(given)?;
    let work = asked.transfer(sources, folder, Mode::Move, on_conflict)?;
    asked.start(work, true)
}

/// As Shift F6: a change of case alone is a new name, unless another item has it, as can be in
/// WSL.
fn rename(mut asked: Asked, given: &str, name: &str) -> Answer {
    let from = item(given)?;
    names::check(name, false).map_err(|e| e.text())?;
    let from = sources_of(asked.all_on_disk(vec![from])?).remove(0).path;
    let folder = path::parent(&from).ok_or_else(|| a_root(&from))?;
    let to = path::join(&folder, name);
    let session = asked.session;
    let taken = if from == to {
        true
    } else if path::same(&from, &to) {
        let mut taken = false;
        let mut look = |some: Vec<Entry>| taken |= some.iter().any(|e| &*e.name == name);
        let dirs = &session.agents.sources.dirs;
        let listed = dirs.list(&folder, BATCH, &|| session.is_over(), &mut look);
        listed.map_err(|e| asked.unseen(&folder, e))?;
        taken
    } else {
        session.agents.sources.ops.name_taken(&to).is_some()
    };
    if taken {
        return Err(NameRefusal::Exists(name.into()).text());
    }
    asked.start(Work::Rename { from, to }, true)
}

/// As F7: the folders above that are missing are made too.
fn create_folder(mut asked: Asked, given: &str) -> Answer {
    let path = item(given)?;
    if asked.find(&path)?.is_some() {
        return Err(format!("{} existe déjà.", quoted(&path)));
    }
    let mut above = path::parent(&path);
    loop {
        let Some(at) = above else {
            let root = path::root(&path).unwrap_or_default();
            return Err(gone(&root));
        };
        match asked.find(&at)? {
            Some(found) => break writable(found)?,
            None => above = path::parent(&at),
        }
    }
    let undoable = asked.bin_at(&path);
    asked.start(Work::NewFolder { path }, undoable)
}

fn compress(mut asked: Asked, sources: &[String], archive: &str) -> Answer {
    let given = items(sources, MOST)?;
    let archive = item(archive)?;
    let format = PackFormat::of(&archive.to_string_lossy()).ok_or_else(|| {
        format!(
            "Le nom d'une archive finit par .zip, .7z, .tar.gz ou .tar.zst : {} ne convient pas.",
            quoted(&archive)
        )
    })?;
    let folder = path::parent(&archive).ok_or_else(|| a_root(&archive))?;
    asked.is_folder(&folder)?;
    let sources = sources_of(asked.all_on_disk(given)?);
    let undoable = asked.bin_at(&folder);
    let hub = &asked.session.agents.hub;
    let level = hub.read(|core| core.settings().prefs.archives.level);
    // (`archives.deleteAfter` is for the person's: an agent asks for each deletion)
    let level = level.ok_or(CLOSING)?;
    let work = check::compress(sources, archive, format, level, false)?;
    asked.start(work, undoable)
}

fn extract(mut asked: Asked, archives: &[String], folder: &str, on_conflict: OnClash) -> Answer {
    let given = items(archives, MOST)?;
    let folder = asked.folder(folder)?;
    let archives = whole_archives(&mut asked, given)?;
    let undoable = asked.bin_at(&folder);
    let work = check::unpack(&archives, folder, rule(on_conflict))?;
    asked.start(work, undoable)
}

/// The archives `given`, on the disk.
fn whole_archives(asked: &mut Asked, given: Vec<PathBuf>) -> Result<Vec<Source>, String> {
    let found = asked.find_all(given)?;
    let archives = sources_of(on_disk(
        found,
        "Une archive qui est dans une autre se copie d'abord sur le disque.",
    )?);
    match archives.iter().find(|a| a.is_dir) {
        Some(dir) => {
            let dir = quoted(&dir.path);
            Err(format!("{dir} est un dossier, pas une archive."))
        }
        None => Ok(archives),
    }
}

/// As Alt Shift F9, for one archive or one part of a set.
fn test(mut asked: Asked, archive: String) -> Answer {
    let archives = whole_archives(&mut asked, items(&[archive], 1)?)?;
    let archives: Vec<PathBuf> = archives.into_iter().map(|a| a.path).collect();
    let files = &asked.session.agents.sources.dups;
    let online = |a: &&PathBuf| (files.facts(a)).is_some_and(|f| is_online_only(f.attrs));
    if let Some(archive) = archives.iter().find(online) {
        return Err(format!(
            "{} est en ligne seulement : le tester le téléchargerait en entier. La personne peut d'abord le rendre disponible sur ce PC.",
            quoted(archive)
        ));
    }
    asked.start(Work::Check { archives }, false)
}

fn recycle(mut asked: Asked, paths: &[String]) -> Answer {
    let given = items(paths, MOST)?;
    let sources = sources_of(asked.all_on_disk(given)?);
    let paths: Vec<PathBuf> = sources.iter().map(|s| s.path.clone()).collect();
    let agents = &asked.session.agents;
    let stop = || asked.session.is_over() || agents.hub.quitting();
    // (it reads the size of everything there: neither a client that left nor Hold closing waits for
    // it, and nothing starts then)
    let refused = agents.sources.ops.not_for_bin(&paths, &stop);
    asked.goes_on()?;
    if agents.hub.quitting() {
        return Err(CLOSING.into());
    }
    if let Some(why) = bin_refusal(&refused) {
        return Err(why);
    }
    asked.start(Work::Recycle { sources }, true)
}

/// Why the bin does not have what was asked: the items `refused` for the first of these reasons
/// there is, the bin never taking them, no room, no size.
fn bin_refusal(refused: &[(PathBuf, BinRefusal)]) -> Option<String> {
    const ASKS: &str = "l'outil delete_permanently lui demande une suppression définitive.";
    let of = |why: BinRefusal| -> Option<String> {
        let all = refused.iter().filter(|(_, w)| *w == why);
        let all: Vec<PathBuf> = all.map(|(p, _)| p.clone()).collect();
        (!all.is_empty()).then(|| several(&all))
    };
    if let Some(items) = of(BinRefusal::Never) {
        return Some(format!(
            "La corbeille ne prend pas {items} : rien n'y a été mis. L'outil delete_permanently demande à la personne une suppression définitive."
        ));
    }
    if let Some(items) = of(BinRefusal::NoRoom) {
        return Some(format!(
            "La corbeille n'a plus assez de place pour {items}, et Windows en ferait en supprimant définitivement ce qu'elle a de plus ancien : rien n'y a été mis. La personne peut vider la corbeille ou lui donner plus de place ; {ASKS}"
        ));
    }
    let items = of(BinRefusal::Unmeasured)?;
    Some(format!(
        "Hold n'a pas pu vérifier que la corbeille a la place de {items} : rien n'y a été mis. La personne peut le faire elle-même ; {ASKS}"
    ))
}

/// Asks the person: nothing starts. What each item is now is read here, so that no other that takes
/// its name before the answer is deleted.
fn delete_permanently(mut asked: Asked, paths: &[String]) -> Answer {
    let given = items(paths, MOST_DELETED)?;
    let all = asked.all_on_disk(given)?;
    let session = asked.session;
    let mut items = Vec::with_capacity(all.len());
    let mut unknown = Vec::new();
    for Here { source, real } in all {
        asked.goes_on()?;
        match session.agents.sources.ops.identity(&source.path) {
            Some(seen) => items.push(ToDelete { source, seen, real }),
            None => unknown.push(source.path),
        }
    }
    if !unknown.is_empty() {
        return Err(format!(
            "Rien ne permet de reconnaître {} à coup sûr au moment de l'accord : rien n'est demandé.",
            several(&unknown)
        ));
    }
    let agent = agent(session)?;
    asked.started(false, move |core| {
        (core.agent_ask_delete(agent, items), Effects::default())
    })
}

/// Something at a path a request names.
pub(super) enum Found {
    OnDisk(Here),
    /// In an archive.
    Inside(ArchivePlace, Member, PathBuf),
}

/// An item of the disk.
pub(super) struct Here {
    /// By the way it was given, under the name the disk has for it.
    pub source: Source,
    /// Where it really is ([`Looked::real`](crate::ops::Looked::real)): two ways to one item are
    /// told by it.
    real: PathBuf,
}

/// The entries of a folder of an archive, by their name without case.
struct Inside {
    place: ArchivePlace,
    entries: HashMap<String, Vec<Entry>>,
}

/// A request being checked.
pub(super) struct Asked<'a> {
    pub(super) session: &'a Session,
    pub(super) env: &'a Env,
    /// The folders already looked for in an archive: `None`, not in one.
    inside: HashMap<PathBuf, Option<Inside>>,
}

impl<'a> Asked<'a> {
    pub(super) fn new(session: &'a Session, env: &'a Env) -> Self {
        Self {
            session,
            env,
            inside: HashMap::new(),
        }
    }

    /// Fails once the session is over: nothing is looked at any more.
    pub(super) fn goes_on(&self) -> Result<(), String> {
        match self.session.is_over() {
            true => Err(STOPPED.into()),
            false => Ok(()),
        }
    }

    /// Why `path` could not be looked at.
    pub(super) fn unseen(&self, path: &Path, error: ListError) -> String {
        let why = match error {
            ListError::Cancelled => return STOPPED.into(),
            ListError::Archive(ArchiveFault::PasswordNeeded | ArchiveFault::PasswordWrong) => {
                messages::ARCHIVE_LOCKED.into()
            }
            error => messages::error_text(error, &*self.env.os_message),
        };
        format!("{} : {why}", quoted(path))
    }

    /// What is at `path`, on the disk or in an archive; `None` for nothing.
    pub(super) fn find(&mut self, path: &Path) -> Result<Option<Found>, String> {
        self.goes_on()?;
        let (Some(dir), Some(name)) = (path::parent(path), path::file_name(path)) else {
            // (a root)
            return match self.session.agents.sources.ops.look(path) {
                Ok(there) => Ok(Some(Found::OnDisk(Here {
                    source: Source {
                        path: path.to_path_buf(),
                        name: path.to_string_lossy().into_owned(),
                        is_dir: there.is_dir,
                    },
                    real: path::one_wsl(there.real),
                }))),
                Err(ListError::NotFound) => Ok(None),
                Err(e) => Err(self.unseen(path, e)),
            };
        };
        match self.session.agents.sources.ops.look(path) {
            Ok(there) => {
                let real = path::one_wsl(there.real);
                let name = path::file_name(&real).unwrap_or(name);
                let source = Source::new(&dir, name, there.is_dir);
                return Ok(Some(Found::OnDisk(Here { source, real })));
            }
            Err(ListError::NotFound | ListError::NotADirectory | ListError::InvalidName) => {}
            Err(e) => return Err(self.unseen(path, e)),
        }
        if !self.inside.contains_key(&dir) {
            let inside = self.read_inside(&dir)?;
            self.inside.insert(dir.clone(), inside);
        }
        let Some(Some(inside)) = self.inside.get(&dir) else {
            return Ok(None);
        };
        let alike = inside.entries.get(&name.to_lowercase());
        let entry = alike.and_then(|all| all.iter().find(|e| &*e.name == name).or(all.first()));
        Ok(entry.map(|e| {
            let member = Member {
                path: match inside.place.inner.as_str() {
                    "" => e.name.to_string(),
                    inner => format!("{inner}/{}", e.name),
                },
                is_dir: e.is_dir(),
                size: if e.is_dir() { 0 } else { e.size },
            };
            Found::Inside(inside.place.clone(), member, path.to_path_buf())
        }))
    }

    /// The entries of the folder `dir` of an archive; `None` when it is in none. A folder of the
    /// disk is not listed to its end.
    fn read_inside(&self, dir: &Path) -> Result<Option<Inside>, String> {
        // (`cancelled` and the two others are called in turn, and all see it)
        let place: Cell<Option<ArchivePlace>> = Cell::new(None);
        let (archive, disk) = (Cell::new(false), Cell::new(false));
        let mut entries: HashMap<String, Vec<Entry>> = HashMap::new();
        let cancelled = || disk.get() || self.session.is_over();
        let listed = self.session.agents.sources.dirs.list_placed(
            dir,
            BATCH,
            &cancelled,
            &mut |told| {
                if let Place::Archive(a) = told {
                    archive.set(true);
                    place.set(Some(a));
                }
            },
            &mut |some| {
                if !archive.get() {
                    disk.set(true);
                    return;
                }
                for e in some {
                    entries.entry(e.name.to_lowercase()).or_default().push(e);
                }
            },
        );
        self.goes_on()?;
        let place = place.into_inner();
        match (listed, place) {
            (Ok(_), Some(place)) => Ok(Some(Inside { place, entries })),
            (Err(ListError::NotFound | ListError::NotADirectory), _) => Ok(None),
            (Err(e @ ListError::Archive(_)), _) => Err(self.unseen(dir, e)),
            // (a folder of the disk, whose item is not there)
            _ => Ok(None),
        }
    }

    /// What is at each of `paths`: refused for the first where nothing is.
    fn find_all(&mut self, paths: Vec<PathBuf>) -> Result<Vec<Found>, String> {
        let found = paths
            .into_iter()
            .map(|p| self.find(&p)?.ok_or_else(|| gone(&p)));
        found.collect()
    }

    /// `paths` on the disk, to be changed there.
    fn all_on_disk(&mut self, paths: Vec<PathBuf>) -> Result<Vec<Here>, String> {
        let mut all = Vec::with_capacity(paths.len());
        for p in paths {
            match self.find(&p)?.ok_or_else(|| gone(&p))? {
                Found::OnDisk(s) => all.push(s),
                Found::Inside(..) => return Err(read_only(&p)),
            }
        }
        apart(all)
    }

    /// Where the folder `path` really is; as it is given when the disk does not say.
    pub(super) fn settled(&self, path: &Path) -> PathBuf {
        let real = self.session.agents.sources.ops.settled(path);
        path::one_wsl(real.unwrap_or_else(|| path.to_path_buf()))
    }

    /// The number of the item at `real`, where it tells it from another: those of WSL's server are
    /// each distribution's own.
    fn number(&self, real: &Path) -> Option<u128> {
        if path::is_wsl(real) {
            return None;
        }
        self.session.agents.sources.ops.identity(real)?.id
    }

    /// The copy or the move of `all` to `folder`, whatever the ways they are given by: in their own
    /// folder a copy goes beside, and a move is refused; so is a folder into itself. When a part of
    /// them only is there already, a question would be asked about each and itself.
    fn transfer(
        &self,
        all: Vec<Here>,
        folder: PathBuf,
        mode: Mode,
        on_conflict: OnClash,
    ) -> Result<Work, String> {
        let real = self.settled(&folder);
        let there = |h: &Here| path::parent(&h.real).is_some_and(|up| path::same(&up, &real));
        if all.iter().all(there) {
            // (« skip » beside itself: every name is taken)
            return match mode {
                Mode::Copy if on_conflict != OnClash::Skip => Ok(Work::Duplicate {
                    sources: sources_of(all),
                    name: None,
                }),
                _ => Err(DestRefusal::MoveInPlace.text()),
            };
        }
        if let Some(h) = all.iter().find(|h| there(h)) {
            let path = quoted(&h.source.path);
            return Err(format!("{path} est déjà dans ce dossier."));
        }
        let into = |h: &&Here| h.source.is_dir && dest::inside(&real, &h.real);
        if let Some(h) = all.iter().find(into) {
            let name = h.source.name.clone();
            return Err(DestRefusal::IntoItself { name, mode }.text());
        }
        self.no_doubt(&all, &folder, &real, mode)?;
        check::transfer(sources_of(all), folder, mode, rule(on_conflict))
    }

    /// Refuses a move to `folder`, `real` once settled, from what may be that folder by a share, and
    /// a folder into what may be itself: only the numbers tell. They are looked at over the network
    /// alone, where a path may not say where it leads: a disk cloned from another has the same ones,
    /// and so may two PCs made from one image. That is why it is a doubt, and why a copy still goes
    /// to the folder it was given.
    fn no_doubt(&self, all: &[Here], folder: &Path, real: &Path, mode: Mode) -> Result<(), String> {
        let apart = |h: &&Here| {
            (on_network(&h.real) || on_network(real)) && path::root(&h.real) != path::root(real)
        };
        let far: Vec<&Here> = all.iter().filter(apart).collect();
        if far.is_empty() {
            return Ok(());
        }
        let Some(number) = self.number(real) else {
            return Ok(());
        };
        let same_path = "rien n'est commencé. Donnez les deux par le même chemin.";
        if mode == Mode::Move {
            let mut seen = HashSet::new();
            for h in &far {
                self.goes_on()?;
                let Some(up) = path::parent(&h.real) else {
                    continue;
                };
                if seen.insert(up.clone()) && self.number(&up) == Some(number) {
                    let given = path::parent(&h.source.path).unwrap_or(up);
                    return Err(format!(
                        "{} et {} semblent être le même dossier, par deux chemins : {same_path}",
                        quoted(&given),
                        quoted(folder)
                    ));
                }
            }
        }
        if !far.iter().any(|h| h.source.is_dir) {
            return Ok(());
        }
        let mut above = vec![number];
        let mut at = path::parent(real);
        while let Some(folder) = at {
            above.extend(self.number(&folder));
            at = path::parent(&folder);
        }
        for h in far.iter().filter(|h| h.source.is_dir) {
            self.goes_on()?;
            if self.number(&h.real).is_some_and(|n| above.contains(&n)) {
                return Err(format!(
                    "{} semble être {}, ou être dedans, par un autre chemin : {same_path}",
                    quoted(folder),
                    quoted(&h.source.path)
                ));
            }
        }
        Ok(())
    }

    /// The folder `given`, which is there and can be written in.
    pub(super) fn folder(&mut self, given: &str) -> Result<PathBuf, String> {
        let folder = whole(given)?;
        self.is_folder(&folder)?;
        Ok(folder)
    }

    fn is_folder(&mut self, folder: &Path) -> Result<(), String> {
        if path::server(folder).is_some() {
            // (the windows' sentence)
            let refused = dest::not_a_server(folder);
            return refused.map_err(|e| e.text());
        }
        writable(self.find(folder)?.ok_or_else(|| {
            format!(
                "Le dossier {} n'existe pas : créez-le d'abord.",
                quoted(folder)
            )
        })?)
    }

    /// Whether the recycle bin takes what is made in `folder`, or at that path: an undo needs it.
    pub(super) fn bin_at(&self, folder: &Path) -> bool {
        // (the bin of a drive may have a size, and the folder's own would be counted)
        let made = path::join(folder, ".hold-undo");
        let refused = self.session.agents.sources.ops.bin_refused(&[made]);
        refused.is_empty()
    }

    /// Starts `work`, all checked.
    pub(super) fn start(&self, work: Work, undoable: bool) -> Answer {
        // (the disk itself, whatever the texts said: no file is gone through as a folder)
        if let Some(why) = crate::archives::refused(&work) {
            return Err(match why.archive {
                Some(archive) => read_only(&archive),
                None => why.text,
            });
        }
        let agent = agent(self.session)?;
        // (by a link or another share it may act on what waits to be deleted for good)
        let elsewhere = self.elsewhere(&work);
        self.started(undoable, move |core| {
            core.agent_start_at(agent, work, undoable, elsewhere)
        })
    }

    /// What `work` touches, where that really is.
    pub(super) fn elsewhere(&self, work: &Work) -> Touched {
        let mut folders = HashMap::new();
        (work.touched()).elsewhere(|p, through| self.real(p, through, &mut folders))
    }

    /// Where `path` really is, there or not yet: the folders above are gone through, and itself with
    /// `through`. `folders` has those already looked for.
    fn real(&self, path: &Path, through: bool, folders: &mut HashMap<PathBuf, PathBuf>) -> PathBuf {
        let ops = &self.session.agents.sources.ops;
        if let Some(real) = through.then(|| ops.settled(path)).flatten() {
            return path::one_wsl(real);
        }
        let (Some(up), Some(name)) = (path::parent(path), path::file_name(path)) else {
            return self.settled(path);
        };
        if let Some(up) = folders.get(&up) {
            return path::join(up, name);
        }
        let real = self.real(&up, true, folders);
        let at = path::join(&real, name);
        folders.insert(up, real);
        at
    }

    /// Applies `ask`, which gives an operation its number, and says how it began: one that is over
    /// at once was refused by the state, or its agent left. Refused past the operations an agent may
    /// have unfinished.
    pub(super) fn started(
        &self,
        undoable: bool,
        ask: impl FnOnce(&mut Core) -> (OpId, Effects) + Send + 'static,
    ) -> Answer {
        self.goes_on()?;
        let agent = agent(self.session)?;
        let begun = move |core: &mut Core| {
            if let Err(why) = core.agent_room(agent) {
                return (Err(why), Effects::default());
            }
            let (id, fx) = ask(core);
            (Ok((id, core.agent_op(id))), fx)
        };
        let hub = &self.session.agents.hub;
        let (id, op) = hub.intent_wait(begun).ok_or(CLOSING)??;
        match op {
            Some(op) if op.state == AgentOpState::Failed => {
                let why = op.errors.into_iter().next().map(|e| e.message);
                Err(why.unwrap_or_else(|| super::session::BROKEN.into()))
            }
            Some(op) if op.state == AgentOpState::Cancelled => Err(STOPPED.into()),
            op => Ok(Reply::Started {
                id,
                undoable: op.map_or(undoable, |op| op.undoable),
            }),
        }
    }
}

/// The path `given`, whole and tidied, each of its names one Windows can hold: neither a device's,
/// nor a stream of a file, nor one whose end Windows would drop, which would be another file's.
pub(super) fn whole(given: &str) -> Result<PathBuf, String> {
    let path = absolute(given)?;
    let refused = |e: NameRefusal| format!("{} : {}", quoted(&path), e.text());
    let mut at = path.clone();
    while let (Some(up), Some(name)) = (path::parent(&at), path::file_name(&at)) {
        names::check(name, false).map_err(refused)?;
        at = up;
    }
    // (the server and the share; a drive's root has its own `:`)
    if let Some(share) = at.to_string_lossy().strip_prefix(r"\\") {
        let wrong = |c: char| c != '\\' && (names::FORBIDDEN.contains(&c) || c.is_control());
        if share.contains(wrong) {
            return Err(refused(NameRefusal::Forbidden));
        }
    }
    Ok(path)
}

/// The path `given` of something to act on: no root.
fn item(given: &str) -> Result<PathBuf, String> {
    let path = whole(given)?;
    match is_root(&path) {
        true => Err(a_root(&path)),
        false => Ok(path),
    }
}

/// Whether `path` is the root of a drive, a share or a server, or as much: the folder where a
/// distribution of WSL has the drives of Windows, `\\wsl.localhost\Ubuntu\mnt`, or one of them.
pub(super) fn is_root(path: &Path) -> bool {
    let mnt = |path: &Path| {
        let up = path::parent(path);
        path::file_name(path).is_some_and(|n| n.eq_ignore_ascii_case("mnt"))
            && up.is_some_and(|up| path::parent(&up).is_none())
    };
    let Some(up) = path::parent(path) else {
        return true;
    };
    let drive = path::file_name(path).is_some_and(|n| n.len() == 1);
    path::is_wsl(path) && (mnt(path) || (drive && mnt(&up)))
}

/// `all`, if none is a root by where it really is, nor given twice, nor in another.
fn apart(all: Vec<Here>) -> Result<Vec<Here>, String> {
    if let Some(h) = all.iter().find(|h| is_root(&h.real)) {
        return Err(a_root(&h.source.path));
    }
    let (sources, real): (Vec<_>, Vec<_>) = all.into_iter().map(|h| (h.source, h.real)).unzip();
    check::sources_ok(&sources, &real)?;
    let both = sources.into_iter().zip(real);
    Ok(both.map(|(source, real)| Here { source, real }).collect())
}

/// Whether `real` is on a server, WSL's apart.
pub(super) fn on_network(real: &Path) -> bool {
    real.to_string_lossy().starts_with(r"\\") && !path::is_wsl(real)
}

fn sources_of(all: Vec<Here>) -> Vec<Source> {
    all.into_iter().map(|h| h.source).collect()
}

/// Refuses no item, and more than `most`.
pub(super) fn counted(given: usize, most: usize) -> Result<(), String> {
    if given == 0 {
        return Err("Aucun élément n'est donné.".into());
    }
    if given > most {
        return Err(format!(
            "{given} éléments sont donnés, {most} au plus par demande : faites-en plusieurs."
        ));
    }
    Ok(())
}

/// The paths `given`, `most` at most, each once and none in another.
fn items(given: &[String], most: usize) -> Result<Vec<PathBuf>, String> {
    counted(given.len(), most)?;
    let paths: Result<Vec<_>, _> = given.iter().map(|p| item(p)).collect();
    let paths = paths?;
    let as_source = |path: &PathBuf| Source {
        path: path.clone(),
        name: String::new(),
        is_dir: false,
    };
    check::sources_ok(&paths.iter().map(as_source).collect::<Vec<_>>(), &paths)?;
    Ok(paths)
}

/// The members of `found`, when all are in one folder of one archive.
fn all_members(found: &[Found]) -> Option<(&ArchivePlace, Vec<Member>)> {
    let Some(Found::Inside(first, ..)) = found.first() else {
        return None;
    };
    let member = |f: &Found| match f {
        Found::Inside(place, member, _)
            if path::same(&place.file, &first.file) && place.inner == first.inner =>
        {
            Some(member.clone())
        }
        _ => None,
    };
    let members = found.iter().map(member).collect::<Option<Vec<_>>>()?;
    Some((first, members))
}

/// `found`, all on the disk; else `why`, with what is not.
fn on_disk(found: Vec<Found>, why: &str) -> Result<Vec<Here>, String> {
    let here = |f| match f {
        Found::OnDisk(h) => Ok(h),
        Found::Inside(.., path) => Err(format!("{} est dans une archive. {why}", quoted(&path))),
    };
    apart(found.into_iter().map(here).collect::<Result<_, _>>()?)
}

/// Whether something can be written in `found`: a folder of the disk.
fn writable(found: Found) -> Result<(), String> {
    match found {
        Found::OnDisk(h) if h.source.is_dir => Ok(()),
        Found::OnDisk(h) if opens_on_enter(&h.source.name) => Err(read_only(&h.source.path)),
        Found::OnDisk(h) => Err(format!(
            "{} est un fichier, pas un dossier.",
            quoted(&h.source.path)
        )),
        Found::Inside(.., path) => Err(read_only(&path)),
    }
}

fn read_only(path: &Path) -> String {
    format!("{} : {}", quoted(path), messages::ARCHIVE_READ_ONLY)
}

pub(super) fn gone(path: &Path) -> String {
    format!("{} n'existe pas.", quoted(path))
}

pub(super) fn a_root(path: &Path) -> String {
    format!(
        "{} est la racine d'un lecteur, d'un partage ou d'un serveur : Hold n'agit que sur ce qui est dedans.",
        quoted(path)
    )
}

/// `paths` named, the first [`NAMED`] and how many more.
fn several(paths: &[PathBuf]) -> String {
    let named: Vec<String> = paths.iter().take(NAMED).map(|p| quoted(p)).collect();
    let named = named.join(", ");
    match paths.len().saturating_sub(NAMED) {
        0 => named,
        more => format!("{named} et {more} de plus"),
    }
}
