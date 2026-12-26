// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-win/src/ctxmenu.rs at 00303a5, adapted for Hold.

//! Explorer's context menu (`IContextMenu`, the classic menu), with Hold's own rows mixed
//! in: where they go and which of Windows' rows they replace is `hold_core::ctxmenu`'s
//! [`layout`], applied here to the live menu.
//!
//! Everything here runs on a menu thread (`sta::run_menu`) with that thread's hidden window
//! as `owner`, never on the window's thread: a slow shell extension must not freeze Hold.
//! The menu's messages (`WM_INITMENUPOPUP`, `WM_DRAWITEM`…) reach the owner window and are
//! handed to the shell through [`MENU_HOOK`], which is why the owner is the menu thread's
//! own window and not Hold's: a window of another thread would get them on its own thread.
//!
//! Two ways to use it: [`show`] opens the menu at a point and says what was chosen; [`build`]
//! and [`build_deferring`] read it as data ([`ShellItem`]s) for [`invoke`], which is what the
//! tests use (no menu is ever opened in a test).
//!
//! Reduced for Hold: no icons in the data, no "Open file location" of shortcuts, no phone
//! folders. A menu of Hold's rows alone ([`show_own`]) is for an archive's inside, whose paths
//! the shell must never get.

use std::path::{Path, PathBuf};

use hold_core::ctxmenu::{Slot, WinRow, layout};
use windows::Win32::Foundation::{
    E_NOINTERFACE, E_NOTIMPL, E_POINTER, HWND, LPARAM, LRESULT, POINT, WPARAM,
};
use windows::Win32::System::Com::{CoTaskMemFree, IServiceProvider, IServiceProvider_Impl};
use windows::Win32::System::Ole::IObjectWithSite;
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    _SVGIO, CMF_ASYNCVERBSTATE, CMF_CANRENAME, CMF_EXPLORE, CMF_EXTENDEDVERBS, CMF_NORMAL,
    CMIC_MASK_PTINVOKE, CMINVOKECOMMANDINFO, CMINVOKECOMMANDINFOEX, GCS_VERBW, IContextMenu,
    IContextMenu2, IContextMenu3, IFolderView, IFolderView_Impl, ILFindLastID, IShellFolder,
    IShellItem, IShellItemArray, SHBindToObject, SHCreateItemFromIDList,
    SHCreateShellItemArrayFromShellItem, SHParseDisplayName, SVGIO_SELECTION, SVGIO_TYPE_MASK,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreatePopupMenu, DeleteMenu, DestroyMenu, HMENU, InsertMenuItemW, MENUITEMINFOW, MF_BYPOSITION,
    MFS_CHECKED, MFS_DISABLED, MFT_SEPARATOR, MFT_STRING, MIIM_BITMAP, MIIM_FTYPE, MIIM_ID,
    MIIM_STATE, MIIM_STRING, MIIM_SUBMENU, PostMessageW, SW_SHOWNORMAL, SetForegroundWindow,
    TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenuEx, WM_DRAWITEM, WM_INITMENUPOPUP,
    WM_MEASUREITEM, WM_MENUCHAR, WM_NULL,
};
use windows::core::{
    GUID, IUnknown, IUnknownImpl, Interface, PCSTR, PCWSTR, PSTR, PWSTR, implement,
};

pub use hold_core::ctxmenu::{Anchor, ExtraItem, HoldAction, MenuFor, Place};

use crate::sta::MENU_HOOK;
use crate::trace::trace;
use crate::wide::wide;

const CMIC_MASK_UNICODE: u32 = 0x4000;

/// What came of a menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MenuOutcome {
    /// Closed without a choice.
    Dismissed,
    /// Windows' "Rename" was chosen: the app starts its rename in the list. (Hold takes
    /// Windows' Rename out of its menus: only for a menu without Hold's rows.)
    Rename,
    /// A shell verb ran ("properties", "openas", or a handler without a verb: empty).
    Invoked(String),
    /// One of Hold's rows (see [`ExtraItem`]) was chosen: its id.
    Custom(u32),
    /// "New > Folder" of Windows' own New menu, chosen in a folder's menu that has Hold's
    /// rows. The shell's command was NOT run: Hold makes the folder itself (F7), with its own
    /// name field (spec, « Le menu contextuel »).
    NewFolder,
}

/// Command ids of Hold's rows start here, above the shell's (1..=0x7FFF).
pub const EXTRA_BASE: u32 = 0x9000;

/// The shell's last command id.
const SHELL_LAST: u32 = 0x7FFF;

struct Pidl(*mut ITEMIDLIST);
impl Drop for Pidl {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: an id list the shell allocated for us, freed once.
            // https://learn.microsoft.com/windows/win32/api/combaseapi/nf-combaseapi-cotaskmemfree
            unsafe { CoTaskMemFree(Some(self.0 as *const _)) }
        }
    }
}

fn parse(path: &Path) -> anyhow::Result<Pidl> {
    let w = wide(path);
    let mut pidl: *mut ITEMIDLIST = std::ptr::null_mut();
    // SAFETY: `w` is NUL-terminated UTF-16 that outlives the call; the list is ours to free.
    // https://learn.microsoft.com/windows/win32/api/shlobj_core/nf-shlobj_core-shparsedisplayname
    unsafe { SHParseDisplayName(PCWSTR(w.as_ptr()), None, &mut pidl, 0, None)? };
    Ok(Pidl(pidl))
}

fn folder(path: &Path) -> anyhow::Result<IShellFolder> {
    let pidl = parse(path)?;
    // SAFETY: `pidl` is a valid absolute id list for the call's length.
    // https://learn.microsoft.com/windows/win32/api/shlobj_core/nf-shlobj_core-shbindtoobject
    Ok(unsafe { SHBindToObject::<_, _, IShellFolder>(None, pidl.0, None)? })
}

fn menu_for_items(owner: HWND, items: &[PathBuf]) -> anyhow::Result<IContextMenu> {
    let Some(parent) = items.first().and_then(|p| p.parent()) else {
        return ui_object_for_items(owner, items);
    };
    if items.iter().all(|p| p.parent() == Some(parent)) {
        match ui_object_for_items(owner, items) {
            Ok(cm) => return Ok(cm),
            // The signed-in user's profile folder (C:\Users\<name>) is parsed into Windows'
            // own "user files" namespace, not as a child of C:\Users, and that folder refuses
            // the foreign id (rustyfiles issue 801). One item through its real parent, or
            // several through the desktop, as below.
            Err(e) if items.len() == 1 => {
                trace!("context menu through the folder: {e}; through the item's own parent");
                return menu_for_one(owner, &items[0]);
            }
            Err(e) => trace!("context menu through the folder: {e}; through the desktop"),
        }
    }
    // Items of several folders: the default menu is built with the FIRST item's
    // associations, as File Explorer's search results do; the handlers still get every
    // item (rustyfiles issue 743).
    match menu_across_folders(owner, items) {
        Ok(cm) => Ok(cm),
        Err(e) => {
            trace!("context menu across folders with associations: {e}; the plain one");
            ui_object_for_items(owner, items)
        }
    }
}

fn menu_across_folders(owner: HWND, items: &[PathBuf]) -> anyhow::Result<IContextMenu> {
    use std::mem::ManuallyDrop;
    use windows::Win32::UI::Shell::{
        DEFCONTEXTMENU, IQueryAssociations, SHBindToParent, SHCreateDefaultContextMenu,
        SHGetDesktopFolder,
    };
    let abs: Vec<Pidl> = items
        .iter()
        .map(|p| parse(p))
        .collect::<anyhow::Result<_>>()?;
    // SAFETY: `abs[0]` is a valid absolute id list; `last` points into it and is used while
    // it lives.
    // https://learn.microsoft.com/windows/win32/api/shlobj_core/nf-shlobj_core-shbindtoparent
    let assoc: IQueryAssociations = unsafe {
        let mut last: *mut ITEMIDLIST = std::ptr::null_mut();
        let sf: IShellFolder = SHBindToParent(abs[0].0, Some(&mut last))?;
        sf.GetUIObjectOf(owner, &[last as *const ITEMIDLIST], None)?
    };
    // SAFETY: no arguments.
    let desktop = unsafe { SHGetDesktopFolder()? };
    let mut full: Vec<*mut ITEMIDLIST> = abs.iter().map(|p| p.0).collect();
    let mut dcm = DEFCONTEXTMENU {
        hwnd: owner,
        pcmcb: ManuallyDrop::new(None),
        pidlFolder: std::ptr::null_mut(),
        psf: ManuallyDrop::new(Some(desktop)),
        cidl: full.len() as u32,
        apidl: full.as_mut_ptr(),
        punkAssociationInfo: ManuallyDrop::new(Some(assoc.cast()?)),
        cKeys: 0,
        aKeys: std::ptr::null(),
    };
    // SAFETY: `dcm` and the id lists it points at (`abs`, `full`) live until the call
    // returns; the menu keeps its own references, and ours are dropped once after it.
    // https://learn.microsoft.com/windows/win32/api/shlobj_core/nf-shlobj_core-shcreatedefaultcontextmenu
    let cm = unsafe { SHCreateDefaultContextMenu::<IContextMenu>(&dcm) };
    // SAFETY: each `ManuallyDrop` is dropped once, after the call.
    unsafe {
        ManuallyDrop::drop(&mut dcm.psf);
        ManuallyDrop::drop(&mut dcm.punkAssociationInfo);
    }
    Ok(cm?)
}

/// The shell's object (`IContextMenu`…) for `items`. Items of one folder go through that
/// folder, with their own names; items of several folders through the desktop folder with
/// their full id lists, as File Explorer's own search results do (rustyfiles issue 743).
fn ui_object_for_items<T: Interface>(owner: HWND, items: &[PathBuf]) -> anyhow::Result<T> {
    anyhow::ensure!(!items.is_empty(), "no items");
    let parent = items[0]
        .parent()
        .ok_or_else(|| anyhow::anyhow!("no parent"))?;
    let abs: Vec<Pidl> = items
        .iter()
        .map(|p| parse(p))
        .collect::<anyhow::Result<_>>()?;
    if items.iter().all(|p| p.parent() == Some(parent)) {
        let sf = folder(parent)?;
        // SAFETY: each list is a valid absolute id list; its last id lives inside it, and
        // `abs` outlives the call.
        // https://learn.microsoft.com/windows/win32/api/shobjidl_core/nf-shobjidl_core-ishellfolder-getuiobjectof
        let children: Vec<*const ITEMIDLIST> = abs
            .iter()
            .map(|p| unsafe { ILFindLastID(p.0) as *const _ })
            .collect();
        return Ok(unsafe { sf.GetUIObjectOf(owner, &children, None)? });
    }
    // SAFETY: no arguments; then full id lists that outlive the call.
    let desktop = unsafe { windows::Win32::UI::Shell::SHGetDesktopFolder()? };
    let full: Vec<*const ITEMIDLIST> = abs.iter().map(|p| p.0 as *const _).collect();
    Ok(unsafe { desktop.GetUIObjectOf(owner, &full, None)? })
}

/// Bound through the item's real parent in the shell namespace, so drive roots (`C:\`,
/// parent "This PC") work too.
fn menu_for_one(owner: HWND, item: &Path) -> anyhow::Result<IContextMenu> {
    let abs = parse(item)?;
    let mut last: *mut ITEMIDLIST = std::ptr::null_mut();
    // SAFETY: `abs` is a valid absolute id list; `last` points into it and is used while it
    // lives.
    // https://learn.microsoft.com/windows/win32/api/shlobj_core/nf-shlobj_core-shbindtoparent
    let sf: IShellFolder =
        unsafe { windows::Win32::UI::Shell::SHBindToParent(abs.0, Some(&mut last))? };
    let children = [last as *const ITEMIDLIST];
    // SAFETY: as above.
    Ok(unsafe { sf.GetUIObjectOf(owner, &children, None)? })
}

/// Minimal site given to a folder background's `IContextMenu` (`menu_for_background`).
///
/// WHY (rustyfiles issue 837): when Windows initializes or invokes a cascading background
/// verb ("Give access to", nested `shell` keys…), it asks its site for `IFolderView` and
/// reads `Items(SVGIO_SELECTION, IID_IShellItemArray)` to get the folder the command applies
/// to. Without a site those submenus stay empty.
#[implement(IServiceProvider, IFolderView, Agile = false)]
struct BackgroundSite {
    folder: IShellFolder,
    item: IShellItem,
}

impl IServiceProvider_Impl for BackgroundSite_Impl {
    fn QueryService(
        &self,
        guidservice: *const GUID,
        riid: *const GUID,
        ppvobject: *mut *mut core::ffi::c_void,
    ) -> windows::core::Result<()> {
        if guidservice.is_null() || riid.is_null() || ppvobject.is_null() {
            return Err(E_POINTER.into());
        }
        // SAFETY: the three pointers were checked non-null; COM's contract makes them
        // valid for the call. The interface handed out carries its own reference.
        // https://learn.microsoft.com/windows/win32/api/servprov/nf-servprov-iserviceprovider-queryservice(refguid_refiid_void)
        unsafe {
            *ppvobject = std::ptr::null_mut();
            if *guidservice == IFolderView::IID {
                if *riid == IFolderView::IID {
                    let fv: IFolderView = self.to_interface();
                    *ppvobject = fv.into_raw();
                    return Ok(());
                }
                if *riid == IUnknown::IID {
                    let unk: IUnknown = self.to_interface::<IFolderView>().cast()?;
                    *ppvobject = unk.into_raw();
                    return Ok(());
                }
            }
        }
        Err(E_NOINTERFACE.into())
    }
}

impl IFolderView_Impl for BackgroundSite_Impl {
    fn GetCurrentViewMode(&self) -> windows::core::Result<u32> {
        Err(E_NOTIMPL.into())
    }
    fn SetCurrentViewMode(&self, _: u32) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn GetFolder(
        &self,
        riid: *const GUID,
        ppv: *mut *mut core::ffi::c_void,
    ) -> windows::core::Result<()> {
        if riid.is_null() || ppv.is_null() {
            return Err(E_POINTER.into());
        }
        // SAFETY: both pointers were checked non-null; `query` writes an owned reference.
        // https://learn.microsoft.com/windows/win32/api/shobjidl_core/nf-shobjidl_core-ifolderview-getfolder
        unsafe {
            *ppv = std::ptr::null_mut();
            if *riid == IShellItem::IID {
                return self.item.query(riid, ppv).ok();
            }
            self.folder.query(riid, ppv).ok()
        }
    }
    fn Item(&self, _: i32) -> windows::core::Result<*mut ITEMIDLIST> {
        Err(E_NOTIMPL.into())
    }
    fn ItemCount(&self, _: &_SVGIO) -> windows::core::Result<i32> {
        Err(E_NOTIMPL.into())
    }
    fn Items(
        &self,
        uflags: &_SVGIO,
        riid: *const GUID,
        ppv: *mut *mut core::ffi::c_void,
    ) -> windows::core::Result<()> {
        if riid.is_null() || ppv.is_null() {
            return Err(E_POINTER.into());
        }
        // SAFETY: both pointers were checked non-null; `query` writes an owned reference.
        // https://learn.microsoft.com/windows/win32/api/shobjidl_core/nf-shobjidl_core-ifolderview-items
        unsafe {
            *ppv = std::ptr::null_mut();
            if (uflags.0 & SVGIO_TYPE_MASK.0) == SVGIO_SELECTION.0 && *riid == IShellItemArray::IID
            {
                let arr: IShellItemArray = SHCreateShellItemArrayFromShellItem(&self.item)?;
                return arr.query(riid, ppv).ok();
            }
        }
        Err(E_NOTIMPL.into())
    }
    fn GetSelectionMarkedItem(&self) -> windows::core::Result<i32> {
        Err(E_NOTIMPL.into())
    }
    fn GetFocusedItem(&self) -> windows::core::Result<i32> {
        Err(E_NOTIMPL.into())
    }
    fn GetItemPosition(&self, _: *const ITEMIDLIST) -> windows::core::Result<POINT> {
        Err(E_NOTIMPL.into())
    }
    fn GetSpacing(&self, _: *mut POINT) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn GetDefaultSpacing(&self) -> windows::core::Result<POINT> {
        Err(E_NOTIMPL.into())
    }
    fn GetAutoArrange(&self) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn SelectItem(&self, _: i32, _: u32) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn SelectAndPositionItems(
        &self,
        _: u32,
        _: *const *const ITEMIDLIST,
        _: *const POINT,
        _: u32,
    ) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }
}

/// Clears a [`BackgroundSite`] attached via `SetSite` when the menu finishes.
struct AttachedSite(IObjectWithSite);
impl Drop for AttachedSite {
    fn drop(&mut self) {
        // SAFETY: the object we attached the site to; clearing it takes no pointer.
        // https://learn.microsoft.com/windows/win32/api/ocidl/nf-ocidl-iobjectwithsite-setsite
        let _ = unsafe { self.0.SetSite(None) };
    }
}

fn menu_for_background(
    owner: HWND,
    dir: &Path,
) -> anyhow::Result<(IContextMenu, Option<AttachedSite>)> {
    let pidl = parse(dir)?;
    // SAFETY: `pidl` is a valid absolute id list that outlives both calls.
    // https://learn.microsoft.com/windows/win32/api/shobjidl_core/nf-shobjidl_core-ishellfolder-createviewobject
    let sf: IShellFolder = unsafe { SHBindToObject(None, pidl.0, None)? };
    let cm: IContextMenu = unsafe { sf.CreateViewObject(owner)? };
    let mut attached = None;
    // SAFETY: as above; the site is a COM object of ours, cleared by `AttachedSite`.
    if let Ok(item) = unsafe { SHCreateItemFromIDList::<IShellItem>(pidl.0) }
        && let Ok(ows) = cm.cast::<IObjectWithSite>()
    {
        let site: IServiceProvider = BackgroundSite { folder: sf, item }.into();
        if unsafe { ows.SetSite(&site) }.is_ok() {
            attached = Some(AttachedSite(ows));
        }
    }
    Ok((cm, attached))
}

/// What a shell menu is built for.
#[derive(Debug, Clone)]
pub enum ShellTarget {
    /// Entries of one folder (the selection, or the entry under the pointer).
    Items(Vec<PathBuf>),
    /// A single item through its real parent (a drive root).
    One(PathBuf),
    /// The empty part of a folder's list.
    Background(PathBuf),
}

/// A row of the menu, read as data.
#[derive(Debug, Clone)]
pub struct ShellItem {
    /// Command id for [`invoke`] (Hold's rows: [`EXTRA_BASE`] and up); 0 for separators and
    /// submenus.
    pub id: u32,
    /// Its words, without `&` marks.
    pub label: String,
    /// Text after a tab in the label (shortcut hint), if any.
    pub hint: Option<String>,
    /// Lowercased access key from a single `&` in the raw label.
    pub mnemonic: Option<char>,
    /// Canonical verb ("open", "properties"…), empty if the handler has none (and for
    /// Hold's rows).
    pub verb: String,
    /// Greyed out when false.
    pub enabled: bool,
    /// A check mark before it.
    pub checked: bool,
    /// A separator line.
    pub separator: bool,
    /// A submenu's rows.
    pub children: Vec<ShellItem>,
    /// A submenu [`build_deferring`] left unfilled (the shell fills it when it opens, and
    /// that is slow: "Open with" took 70–210 ms in rustyfiles): its rows come from
    /// [`fill_deferred`] under this number.
    pub deferred: Option<u8>,
}

/// At most this many submenus are left for later in one menu; any more are filled at once.
pub const MAX_DEFERRED: usize = 4;

struct Session {
    id: u64,
    cm: IContextMenu,
    /// Site attached to a background `IContextMenu`, cleared on drop before `cm` releases.
    site: Option<AttachedSite>,
    /// The folder a command runs in (see [`working_dir`]).
    dir: Option<PathBuf>,
    hmenu: HMENU,
    /// The submenus left unfilled, in [`ShellItem::deferred`]'s order: their position in
    /// the top level and their menu.
    deferred: Vec<(u32, HMENU)>,
    /// The items the menu is for (none for a folder's background).
    items: Vec<PathBuf>,
    /// Whether Hold's rows are in it (Windows' New > Folder is then Hold's).
    own_rows: bool,
}

impl Drop for Session {
    fn drop(&mut self) {
        self.site = None;
        // SAFETY: the menu this session made, destroyed once with its submenus.
        // https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-destroymenu
        unsafe {
            let _ = DestroyMenu(self.hmenu);
        }
    }
}

thread_local! {
    /// The live menus of this menu thread, newest last (each kept until invoked or
    /// released; the oldest goes when there are more than `MAX_SESSIONS`).
    static SESSIONS: std::cell::RefCell<Vec<Session>> = const { std::cell::RefCell::new(Vec::new()) };
}
const MAX_SESSIONS: usize = 4;

fn keep_session(s: Session) {
    // Evicted sessions are dropped after SESSIONS is released: COM teardown can pump STA
    // messages and re-enter build or release.
    let mut evicted = Vec::new();
    SESSIONS.with(|v| {
        let mut v = v.borrow_mut();
        v.push(s);
        while v.len() > MAX_SESSIONS {
            evicted.push(v.remove(0));
        }
    });
    drop(evicted);
}

fn take_session(id: u64) -> Option<Session> {
    SESSIONS.with(|v| {
        let mut v = v.borrow_mut();
        let i = v.iter().position(|s| s.id == id)?;
        Some(v.remove(i))
    })
}
static NEXT_SESSION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

/// The folder a command of `target`'s menu runs in, as Explorer gives it: the items' folder,
/// or the folder itself for its empty part (rustyfiles issue 290: "Run with PowerShell" ran
/// in the program's own working folder).
fn working_dir(target: &ShellTarget) -> Option<PathBuf> {
    match target {
        ShellTarget::Items(items) => items
            .first()
            .and_then(|p| p.parent())
            .map(Path::to_path_buf),
        // (a drive root has no parent: it is its own folder)
        ShellTarget::One(item) => Some(
            item.parent()
                .map_or_else(|| item.clone(), Path::to_path_buf),
        ),
        ShellTarget::Background(dir) => Some(dir.clone()),
    }
}

fn context_menu_for(
    owner: HWND,
    target: &ShellTarget,
) -> anyhow::Result<(IContextMenu, bool, Option<AttachedSite>)> {
    Ok(match target {
        ShellTarget::Items(items) => (menu_for_items(owner, items)?, true, None),
        ShellTarget::One(item) => (menu_for_one(owner, item)?, false, None),
        ShellTarget::Background(dir) => {
            let (cm, site) = menu_for_background(owner, dir)?;
            (cm, false, site)
        }
    })
}

/// A shell menu made and filled by its handlers, with Hold's rows in it.
struct Prepared {
    cm: IContextMenu,
    site: Option<AttachedSite>,
    hmenu: HMENU,
    /// Hold's own submenus (« Affichage ▸ »): the shell is not asked to fill them.
    own_submenus: Vec<isize>,
}

/// Makes `target`'s shell menu, asks its handlers for their rows, and lays Hold's `extras`
/// in (see [`apply_extras`]).
fn prepare(
    owner: HWND,
    target: &ShellTarget,
    extended: bool,
    extras: &[ExtraItem],
) -> anyhow::Result<Prepared> {
    let (cm, can_rename, site) = context_menu_for(owner, target)?;
    // SAFETY: a fresh menu of this thread, destroyed by the caller (or here on failure);
    // the shell fills ids 1..=0x7FFF.
    // https://learn.microsoft.com/windows/win32/api/shobjidl_core/nf-shobjidl_core-icontextmenu-querycontextmenu
    unsafe {
        let hmenu = CreatePopupMenu()?;
        let flags = query_flags(can_rename, extended, crate::osver::is_win11());
        if let Err(e) = cm.QueryContextMenu(hmenu, 0, 1, SHELL_LAST, flags).ok() {
            let _ = DestroyMenu(hmenu);
            return Err(e.into());
        }
        let own_submenus = apply_extras(&cm, hmenu, extras);
        // the handlers are loaded now: kept loaded (a handler unloaded under its own objects
        // ends the process, rustyfiles issue 605)
        crate::extpin::pin_loaded();
        Ok(Prepared {
            cm,
            site,
            hmenu,
            own_submenus,
        })
    }
}

/// Builds the shell menu for `target`, with Hold's `extras`, and returns it as data plus a
/// session id for [`invoke`]. Submenus that fill themselves on demand (Send to, Open with…)
/// are filled here. Call on a menu thread (`sta::run_menu`).
pub fn build(
    owner: HWND,
    target: &ShellTarget,
    extended: bool,
    extras: &[ExtraItem],
) -> anyhow::Result<(u64, Vec<ShellItem>)> {
    build_ex(owner, target, extended, false, extras)
}

/// [`build`], leaving for later the first-level submenus the shell fills only when they
/// open ("Open with", "Cast to device"): they come back with [`ShellItem::deferred`] set and
/// no rows, and [`fill_deferred`] fills them. Call on a menu thread.
pub fn build_deferring(
    owner: HWND,
    target: &ShellTarget,
    extras: &[ExtraItem],
) -> anyhow::Result<(u64, Vec<ShellItem>)> {
    build_ex(owner, target, false, true, extras)
}

/// Fills the submenus [`build_deferring`] left for later in session `session`: (their
/// [`ShellItem::deferred`] number, their rows). Call on the menu thread of the session.
pub fn fill_deferred(session: u64) -> anyhow::Result<Vec<(u8, Vec<ShellItem>)>> {
    SESSIONS.with(|v| {
        let v = v.borrow();
        let s = v
            .iter()
            .find(|s| s.id == session)
            .ok_or_else(|| anyhow::anyhow!("menu session expired"))?;
        let cm3: Option<IContextMenu3> = s.cm.cast().ok();
        let cm2: Option<IContextMenu2> = s.cm.cast().ok();
        let mut out = Vec::new();
        for (k, &(pos, sub)) in s.deferred.iter().enumerate() {
            // SAFETY: `sub` is a submenu of the session's live menu, on this thread.
            unsafe {
                init_submenu(cm3.as_ref(), cm2.as_ref(), sub, pos);
                let mut children = read_menu(&s.cm, cm3.as_ref(), cm2.as_ref(), sub, 1, None);
                trim_separators(&mut children);
                out.push((k as u8, children));
            }
        }
        // a submenu filled now may have loaded handlers of its own: kept loaded as well
        crate::extpin::pin_loaded();
        Ok(out)
    })
}

/// Lets a submenu that fills itself when it opens (Send to, Open with…) do so.
unsafe fn init_submenu(
    cm3: Option<&IContextMenu3>,
    cm2: Option<&IContextMenu2>,
    sub: HMENU,
    pos: u32,
) {
    let (wp, lp) = (WPARAM(sub.0 as usize), LPARAM(pos as isize));
    // SAFETY: the message Windows sends for a submenu that opens, with a live submenu.
    // https://learn.microsoft.com/windows/win32/api/shobjidl_core/nf-shobjidl_core-icontextmenu3-handlemenumsg2
    unsafe {
        if let Some(c3) = cm3 {
            let mut res = LRESULT(0);
            let _ = c3.HandleMenuMsg2(WM_INITMENUPOPUP, wp, lp, Some(&mut res));
        } else if let Some(c2) = cm2 {
            let _ = c2.HandleMenuMsg(WM_INITMENUPOPUP, wp, lp);
        }
    }
}

/// Verbs of the rows that are greyed out for a reason of their own (nothing to paste,
/// read-only…), not because their state is still to come: a menu with only those greyed
/// rows is not waited for.
const PLAIN_GREY_VERBS: &[&str] = &[
    "cut",
    "copy",
    "paste",
    "pastelink",
    "delete",
    "rename",
    "undelete",
    "link",
];

/// Whether a greyed-out leaf row may be one whose state is still to come (see `build_ex`).
fn needs_state_wait(items: &[ShellItem]) -> bool {
    items.iter().any(|i| {
        if i.separator {
            return false;
        }
        if i.children.is_empty() && i.deferred.is_none() {
            (1..=SHELL_LAST).contains(&i.id)
                && !i.enabled
                && !PLAIN_GREY_VERBS.contains(&i.verb.to_ascii_lowercase().as_str())
        } else {
            needs_state_wait(&i.children)
        }
    })
}

/// Copies the `enabled` of the rows of `fresh` (same menu read again) onto `items`, by
/// command id.
fn apply_states(items: &mut [ShellItem], fresh: &[ShellItem]) {
    for i in items.iter_mut() {
        if i.id != 0
            && let Some(f) = fresh.iter().find(|f| f.id == i.id)
        {
            i.enabled = f.enabled;
        }
        if !i.children.is_empty() {
            let kids: Vec<ShellItem> = fresh
                .iter()
                .filter(|f| f.label == i.label)
                .flat_map(|f| f.children.iter())
                .cloned()
                .collect();
            apply_states(&mut i.children, &kids);
        }
    }
}

/// Lets the messages of this thread run for `ms` milliseconds, so handlers that post their
/// work here can finish it.
fn pump_messages_for(ms: u64) {
    use windows::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, MSG, PM_REMOVE, PeekMessageW, TranslateMessage,
    };
    let end = std::time::Instant::now() + std::time::Duration::from_millis(ms);
    while std::time::Instant::now() < end {
        // SAFETY: this thread's own message queue.
        // https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-peekmessagew
        unsafe {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

/// No separator at an end or after another: rows left out of the data (an empty submenu)
/// would leave theirs.
fn trim_separators(items: &mut Vec<ShellItem>) {
    let mut previous_separator = true;
    items.retain(|c| {
        let keep = !(c.separator && previous_separator);
        previous_separator = c.separator;
        keep
    });
    while items.last().is_some_and(|c| c.separator) {
        items.pop();
    }
}

/// Flags for `IContextMenu::QueryContextMenu`.
///
/// `CMF_ASYNCVERBSTATE` is only passed on Windows 11: Explorer asks for it so Windows omits
/// commands registered for Windows 11's new menu. On Windows 10 there is no new menu.
fn query_flags(can_rename: bool, extended: bool, is_win11: bool) -> u32 {
    let mut flags = CMF_NORMAL | CMF_EXPLORE;
    if is_win11 {
        flags |= CMF_ASYNCVERBSTATE;
    }
    if can_rename {
        flags |= CMF_CANRENAME;
    }
    if extended {
        flags |= CMF_EXTENDEDVERBS;
    }
    flags
}

fn build_ex(
    owner: HWND,
    target: &ShellTarget,
    extended: bool,
    defer: bool,
    extras: &[ExtraItem],
) -> anyhow::Result<(u64, Vec<ShellItem>)> {
    let Prepared {
        cm, site, hmenu, ..
    } = prepare(owner, target, extended, extras)?;
    let cm3: Option<IContextMenu3> = cm.cast().ok();
    let cm2: Option<IContextMenu2> = cm.cast().ok();
    // SAFETY: `hmenu` is the live menu `prepare` made on this thread.
    let (items, deferred) = unsafe {
        // The menu itself is "opened" before it is read, as Windows does for Explorer's: a
        // command whose state comes later (Notepad++'s "Edit with Notepad++") is put in
        // greyed out and only takes its real state then (rustyfiles issues 1713, 1793).
        init_submenu(cm3.as_ref(), cm2.as_ref(), hmenu, 0);
        let mut deferred = Vec::new();
        let mut items = read_menu(
            &cm,
            cm3.as_ref(),
            cm2.as_ref(),
            hmenu,
            0,
            defer.then_some(&mut deferred),
        );
        // Such a command gets its real state a moment later, from the handler's own thread,
        // on the live menu: poll in short steps, return as soon as all have updated.
        if crate::osver::is_win11() && !items.is_empty() && needs_state_wait(&items) {
            const STEP_MS: u64 = 25;
            // (a row that never leaves grey holds the whole menu back this long)
            const MAX_WAIT_MS: u64 = 300;
            let mut waited = 0;
            while waited < MAX_WAIT_MS && needs_state_wait(&items) {
                pump_messages_for(STEP_MS);
                waited += STEP_MS;
                let fresh = read_menu(&cm, cm3.as_ref(), cm2.as_ref(), hmenu, 0, None);
                apply_states(&mut items, &fresh);
            }
        }
        trim_separators(&mut items);
        (items, deferred)
    };
    crate::extpin::pin_loaded();
    let id = NEXT_SESSION.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    keep_session(Session {
        id,
        cm,
        site,
        dir: working_dir(target),
        hmenu,
        deferred,
        items: target_items(target),
        own_rows: !extras.is_empty(),
    });
    Ok((id, items))
}

/// Runs command `id` of session `session` (from [`build`]). `screen` is where the menu was
/// opened (some handlers place their window there). Call on the session's menu thread.
pub fn invoke(
    owner: HWND,
    session: u64,
    id: u32,
    screen: (i32, i32),
) -> anyhow::Result<MenuOutcome> {
    let Some(s) = take_session(session) else {
        anyhow::bail!("menu session expired");
    };
    if id >= EXTRA_BASE {
        return Ok(MenuOutcome::Custom(id - EXTRA_BASE));
    }
    anyhow::ensure!(
        (1..=SHELL_LAST).contains(&id),
        "not a command of the menu: {id}"
    );
    let r = invoke_offset(
        owner,
        &s.cm,
        s.dir.as_deref(),
        &s.items,
        id - 1,
        screen,
        s.own_rows,
    );
    drop(s);
    crate::extpin::pin_loaded();
    r
}

/// Drops the live session `session` (menu closed without a shell command).
pub fn release(session: u64) {
    drop(take_session(session));
}

/// Invokes a canonical verb ("properties", "openas"…) on `target` without showing a menu
/// (Alt Enter: « Propriétés »). Call on a menu thread.
pub fn invoke_verb(
    owner: HWND,
    target: &ShellTarget,
    verb: &str,
    screen: (i32, i32),
) -> anyhow::Result<()> {
    let (cm, _, _site) = context_menu_for(owner, target)?;
    // SAFETY: a menu of this thread, destroyed here; the verb and folder strings outlive
    // the call.
    // https://learn.microsoft.com/windows/win32/api/shobjidl_core/nf-shobjidl_core-icontextmenu-invokecommand
    unsafe {
        // handlers only answer verbs after QueryContextMenu
        let hmenu = CreatePopupMenu()?;
        let _ = cm.QueryContextMenu(hmenu, 0, 1, SHELL_LAST, CMF_NORMAL | CMF_EXPLORE);
        let verb_a = std::ffi::CString::new(verb).unwrap_or_default();
        let verb_w = wide(verb);
        let dir = working_dir(target);
        let dir_a = dir
            .as_ref()
            .filter(|d| d.to_string_lossy().is_ascii())
            .and_then(|d| std::ffi::CString::new(d.to_string_lossy().as_bytes()).ok());
        let dir_w = dir.as_ref().map(wide);
        let info = CMINVOKECOMMANDINFOEX {
            cbSize: std::mem::size_of::<CMINVOKECOMMANDINFOEX>() as u32,
            fMask: CMIC_MASK_UNICODE | CMIC_MASK_PTINVOKE,
            hwnd: owner,
            lpDirectory: dir_a
                .as_ref()
                .map_or(PCSTR::null(), |d| PCSTR(d.as_ptr() as *const u8)),
            lpDirectoryW: dir_w
                .as_ref()
                .map_or(PCWSTR::null(), |d| PCWSTR(d.as_ptr())),
            lpVerb: PCSTR(verb_a.as_ptr() as *const u8),
            lpVerbW: PCWSTR(verb_w.as_ptr()),
            nShow: SW_SHOWNORMAL.0,
            ptInvoke: POINT {
                x: screen.0,
                y: screen.1,
            },
            ..Default::default()
        };
        let r = cm.InvokeCommand(&info as *const _ as *const CMINVOKECOMMANDINFO);
        let _ = DestroyMenu(hmenu);
        crate::extpin::pin_loaded();
        r.map_err(Into::into)
    }
}

fn verb_of(cm: &IContextMenu, offset: usize) -> String {
    let mut buf = [0u16; 256];
    // SAFETY: `buf` holds the number of characters given; asked for the Unicode verb.
    // https://learn.microsoft.com/windows/win32/api/shobjidl_core/nf-shobjidl_core-icontextmenu-getcommandstring
    unsafe {
        cm.GetCommandString(
            offset,
            GCS_VERBW,
            None,
            PSTR(buf.as_mut_ptr() as *mut u8),
            buf.len() as u32,
        )
        .ok()
        .map(|_| crate::wide::from_wide(&buf))
        .unwrap_or_default()
    }
}

/// The items a menu target is for (none for a background).
fn target_items(target: &ShellTarget) -> Vec<PathBuf> {
    match target {
        ShellTarget::Items(v) => v.clone(),
        ShellTarget::One(p) => vec![p.clone()],
        ShellTarget::Background(_) => Vec::new(),
    }
}

/// Whether Windows' own "New > Folder" is Hold's to carry out: a folder's menu (no items)
/// with Hold's rows in it.
fn new_folder_is_ours(verb: &str, items: &[PathBuf], own_rows: bool) -> bool {
    own_rows && items.is_empty() && verb.eq_ignore_ascii_case("NewFolder")
}

fn invoke_offset(
    owner: HWND,
    cm: &IContextMenu,
    dir: Option<&Path>,
    items: &[PathBuf],
    offset: u32,
    (x, y): (i32, i32),
    own_rows: bool,
) -> anyhow::Result<MenuOutcome> {
    let verb = verb_of(cm, offset as usize);
    if verb.eq_ignore_ascii_case("rename") {
        return Ok(MenuOutcome::Rename);
    }
    if dir.is_some() && new_folder_is_ours(&verb, items, own_rows) {
        return Ok(MenuOutcome::NewFolder);
    }
    // (the ANSI copy only for an ASCII path: other text would reach an ANSI handler as UTF-8
    // bytes; Unicode handlers read the W one)
    let dir_a = dir
        .filter(|d| d.to_string_lossy().is_ascii())
        .and_then(|d| std::ffi::CString::new(d.to_string_lossy().as_bytes()).ok());
    let dir_w = dir.map(wide);
    let info = CMINVOKECOMMANDINFOEX {
        lpDirectory: dir_a
            .as_ref()
            .map_or(PCSTR::null(), |d| PCSTR(d.as_ptr() as *const u8)),
        lpDirectoryW: dir_w
            .as_ref()
            .map_or(PCWSTR::null(), |d| PCWSTR(d.as_ptr())),
        cbSize: std::mem::size_of::<CMINVOKECOMMANDINFOEX>() as u32,
        fMask: CMIC_MASK_UNICODE | CMIC_MASK_PTINVOKE,
        hwnd: owner,
        lpVerb: PCSTR(offset as usize as *const u8),
        lpVerbW: PCWSTR(offset as usize as *const u16),
        nShow: SW_SHOWNORMAL.0,
        ptInvoke: POINT { x, y },
        ..Default::default()
    };
    // SAFETY: the command is given by its offset (MAKEINTRESOURCE), the folder strings
    // outlive the call.
    // https://learn.microsoft.com/windows/win32/api/shobjidl_core/nf-shobjidl_core-icontextmenu-invokecommand
    unsafe { cm.InvokeCommand(&info as *const _ as *const CMINVOKECOMMANDINFO) }
        .map(|_| MenuOutcome::Invoked(verb))
        .map_err(Into::into)
}

/// Parses a Win32 menu row's label such as `"&Open\tCtrl+O"` into `(label, shortcut hint,
/// access key)`. `"&&"` stays a literal ampersand.
pub fn parse_label(raw: &str) -> (String, Option<String>, Option<char>) {
    let (text, hint) = match raw.split_once('\t') {
        Some((t, h)) => (t, Some(h.trim().to_string()).filter(|h| !h.is_empty())),
        None => (raw, None),
    };
    let mut out = String::with_capacity(text.len());
    let mut mnemonic = None;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '&' {
            if chars.peek() == Some(&'&') {
                chars.next();
                out.push('&');
            } else if mnemonic.is_none()
                && let Some(&next) = chars.peek()
                && next.is_alphanumeric()
            {
                mnemonic = next.to_lowercase().next();
            }
            continue;
        }
        out.push(c);
    }
    (out.trim().to_string(), hint, mnemonic)
}

/// Whether a command id is one a row may carry: the shell's, or Hold's.
fn is_command(id: u32) -> bool {
    (1..=SHELL_LAST).contains(&id) || id >= EXTRA_BASE
}

unsafe fn read_menu(
    cm: &IContextMenu,
    cm3: Option<&IContextMenu3>,
    cm2: Option<&IContextMenu2>,
    hmenu: HMENU,
    depth: u32,
    // (the top level only) where to leave for later the submenus the shell fills when they
    // open: see `build_deferring`
    mut defer: Option<&mut Vec<(u32, HMENU)>>,
) -> Vec<ShellItem> {
    use windows::Win32::UI::WindowsAndMessaging::{
        GetMenuItemCount, GetMenuItemInfoW, MFT_OWNERDRAW,
    };
    let mut out = Vec::new();
    // SAFETY: `hmenu` is a live menu of this thread.
    // https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-getmenuitemcount
    let n = unsafe { GetMenuItemCount(Some(hmenu)) };
    for i in 0..n.max(0) {
        let mut buf = [0u16; 512];
        let mut mii = MENUITEMINFOW {
            cbSize: std::mem::size_of::<MENUITEMINFOW>() as u32,
            fMask: MIIM_FTYPE | MIIM_STATE | MIIM_ID | MIIM_SUBMENU | MIIM_STRING,
            dwTypeData: PWSTR(buf.as_mut_ptr()),
            cch: (buf.len() - 1) as u32,
            ..Default::default()
        };
        // SAFETY: `mii` states its size and points at `buf`, of `cch` + 1 characters.
        // https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-getmenuiteminfow
        if unsafe { GetMenuItemInfoW(hmenu, i as u32, true, &mut mii) }.is_err() {
            continue;
        }
        if mii.fType.contains(MFT_SEPARATOR) {
            out.push(ShellItem {
                id: 0,
                label: String::new(),
                hint: None,
                mnemonic: None,
                verb: String::new(),
                enabled: false,
                checked: false,
                separator: true,
                children: Vec::new(),
                deferred: None,
            });
            continue;
        }
        let raw = String::from_utf16_lossy(&buf[..(mii.cch as usize).min(buf.len())]);
        let (label, hint, mnemonic) = parse_label(&raw);
        if label.is_empty() || mii.fType.contains(MFT_OWNERDRAW) && label.is_empty() {
            continue;
        }
        let enabled = !mii.fState.contains(MFS_DISABLED);
        let checked = mii.fState.contains(MFS_CHECKED);
        let mut children = Vec::new();
        if !mii.hSubMenu.is_invalid() {
            if depth >= 3 {
                continue;
            }
            // A submenu the shell fills only when it opens holds, until then, one row that
            // repeats its own name ("Open with"). Filling it is what is slow: left for later.
            // SAFETY: a live submenu of this menu.
            if let Some(list) = defer.as_deref_mut()
                && list.len() < MAX_DEFERRED
                && unsafe { is_placeholder_submenu(mii.hSubMenu, &raw) }
            {
                let k = list.len() as u8;
                list.push((i as u32, mii.hSubMenu));
                let verb = if (1..=SHELL_LAST).contains(&mii.wID) {
                    verb_of(cm, (mii.wID - 1) as usize)
                } else {
                    String::new()
                };
                out.push(ShellItem {
                    id: 0,
                    label,
                    hint,
                    mnemonic,
                    verb,
                    enabled,
                    checked,
                    separator: false,
                    children: Vec::new(),
                    deferred: Some(k),
                });
                continue;
            }
            // SAFETY: lazily filled submenus (Send to, Open with…) populate themselves.
            unsafe { init_submenu(cm3, cm2, mii.hSubMenu, i as u32) };
            children = unsafe { read_menu(cm, cm3, cm2, mii.hSubMenu, depth + 1, None) };
            trim_separators(&mut children);
            if children.is_empty() {
                continue;
            }
        }
        let id = if mii.hSubMenu.is_invalid() && is_command(mii.wID) {
            mii.wID
        } else {
            0
        };
        if id == 0 && children.is_empty() {
            continue;
        }
        let verb = if (1..=SHELL_LAST).contains(&id) {
            verb_of(cm, (id - 1) as usize)
        } else {
            String::new()
        };
        out.push(ShellItem {
            id,
            label,
            hint,
            mnemonic,
            verb,
            enabled,
            checked,
            separator: false,
            children,
            deferred: None,
        });
    }
    out
}

/// Whether `sub`, not yet opened, holds only the one row the shell puts in a submenu it
/// fills when it opens: a row with the submenu's own name (`parent_raw`).
unsafe fn is_placeholder_submenu(sub: HMENU, parent_raw: &str) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{GetMenuItemCount, GetMenuItemInfoW};
    // SAFETY: a live submenu; `mii` points at `buf`, of `cch` + 1 characters.
    unsafe {
        if GetMenuItemCount(Some(sub)) != 1 {
            return false;
        }
        let mut buf = [0u16; 512];
        let mut mii = MENUITEMINFOW {
            cbSize: std::mem::size_of::<MENUITEMINFOW>() as u32,
            fMask: MIIM_STRING,
            dwTypeData: PWSTR(buf.as_mut_ptr()),
            cch: (buf.len() - 1) as u32,
            ..Default::default()
        };
        if GetMenuItemInfoW(sub, 0, true, &mut mii).is_err() {
            return false;
        }
        let text = String::from_utf16_lossy(&buf[..(mii.cch as usize).min(buf.len())]);
        !text.is_empty() && text == parent_raw
    }
}

/// The top level of a live shell menu, as [`layout`] reads it.
unsafe fn win_rows(cm: &IContextMenu, hmenu: HMENU) -> Vec<WinRow> {
    use windows::Win32::UI::WindowsAndMessaging::{GetMenuItemCount, GetMenuItemInfoW};
    // SAFETY: a live menu of this thread; `mii` points at `buf`, of `cch` + 1 characters.
    unsafe {
        let n = GetMenuItemCount(Some(hmenu)).max(0);
        (0..n)
            .map(|i| {
                let mut buf = [0u16; 260];
                let mut mii = MENUITEMINFOW {
                    cbSize: std::mem::size_of::<MENUITEMINFOW>() as u32,
                    fMask: MIIM_FTYPE | MIIM_ID | MIIM_STRING,
                    dwTypeData: PWSTR(buf.as_mut_ptr()),
                    cch: (buf.len() - 1) as u32,
                    ..Default::default()
                };
                let read = GetMenuItemInfoW(hmenu, i as u32, true, &mut mii).is_ok();
                let separator = read && mii.fType.contains(MFT_SEPARATOR);
                let verb = if read && !separator && (1..=SHELL_LAST).contains(&mii.wID) {
                    verb_of(cm, (mii.wID - 1) as usize)
                } else {
                    String::new()
                };
                let label = if read && !separator {
                    parse_label(&String::from_utf16_lossy(
                        &buf[..(mii.cch as usize).min(buf.len())],
                    ))
                    .0
                } else {
                    String::new()
                };
                WinRow {
                    verb,
                    label,
                    separator,
                }
            })
            .collect()
    }
}

/// Lays Hold's `extras` into the live shell menu `hmenu`: Windows' rows that Hold's replace
/// go, Hold's go in their places (`hold_core::ctxmenu::layout`). Returns Hold's own
/// submenus.
unsafe fn apply_extras(cm: &IContextMenu, hmenu: HMENU, extras: &[ExtraItem]) -> Vec<isize> {
    let mut own = Vec::new();
    if extras.is_empty() {
        return own;
    }
    // SAFETY: a live menu of this thread; rows are deleted from the bottom up so the
    // positions read before stay right, then Hold's go in at their final positions.
    // https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-deletemenu
    let removed = unsafe {
        let rows = win_rows(cm, hmenu);
        let laid = layout(&rows, extras);
        for &i in laid.removed.iter().rev() {
            let _ = DeleteMenu(hmenu, i as u32, MF_BYPOSITION);
        }
        for (pos, slot) in laid.slots.iter().enumerate() {
            match *slot {
                Slot::Windows(_) => {}
                Slot::Separator => insert_separator(hmenu, pos as u32),
                Slot::Extra(i) => insert_extra(hmenu, pos as u32, &extras[i], &mut own),
            }
        }
        laid.removed.len()
    };
    trace!("context menu: Hold's rows in, {removed} of Windows' rows out");
    own
}

unsafe fn insert_separator(hmenu: HMENU, pos: u32) {
    let mii = MENUITEMINFOW {
        cbSize: std::mem::size_of::<MENUITEMINFOW>() as u32,
        fMask: MIIM_FTYPE,
        fType: MFT_SEPARATOR,
        ..Default::default()
    };
    // SAFETY: a live menu of this thread; `mii` states its size.
    // https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-insertmenuitemw
    unsafe {
        let _ = InsertMenuItemW(hmenu, pos, true, &mii);
    }
}

/// A colour tag's dot for a menu row (lot 8): made once per colour and kept for Hold's life (six
/// small bitmaps; a menu row only borrows its bitmap). `None` when Windows refuses one: the row
/// keeps its name alone.
fn swatch(color: hold_core::tags::TagColor) -> Option<windows::Win32::Graphics::Gdi::HBITMAP> {
    use std::sync::Mutex;
    use windows::Win32::Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateDIBSection, DIB_RGB_COLORS, HBITMAP,
    };
    static MADE: Mutex<[isize; 6]> = Mutex::new([0; 6]);
    let i = hold_core::tags::TagColor::ALL
        .iter()
        .position(|c| *c == color)?;
    let mut made = MADE.lock().unwrap_or_else(|e| e.into_inner());
    if made[i] != 0 {
        return Some(HBITMAP(made[i] as *mut _));
    }
    let side = hold_core::ctxmenu::SWATCH_SIZE;
    let pixels = hold_core::ctxmenu::swatch_pixels(color);
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: side as i32,
            // (negative: the rows top first, as `swatch_pixels` gives them)
            biHeight: -(side as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
    // SAFETY: a 32-bit top-down DIB of `side`² pixels that Windows allocates; `bits` points at
    // its `side * side * 4` bytes, which we fill once, before anyone draws it.
    // https://learn.microsoft.com/windows/win32/api/wingdi/nf-wingdi-createdibsection
    let bmp = unsafe { CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0) }.ok()?;
    if bits.is_null() {
        return None;
    }
    // SAFETY: as above, `pixels` holds exactly `side * side` four-byte pixels.
    unsafe {
        std::ptr::copy_nonoverlapping(
            pixels.as_ptr().cast::<u8>(),
            bits.cast::<u8>(),
            side * side * 4,
        );
    }
    made[i] = bmp.0 as isize;
    Some(bmp)
}

/// Puts one of Hold's rows at `pos`, a submenu with its children when it has some.
unsafe fn insert_extra(hmenu: HMENU, pos: u32, extra: &ExtraItem, own: &mut Vec<isize>) {
    if extra.separator {
        // SAFETY: as the caller's.
        unsafe { insert_separator(hmenu, pos) };
        return;
    }
    let mut label = wide(&extra.label);
    let mut mii = MENUITEMINFOW {
        cbSize: std::mem::size_of::<MENUITEMINFOW>() as u32,
        fMask: MIIM_FTYPE | MIIM_STATE | MIIM_ID | MIIM_STRING,
        fType: MFT_STRING,
        wID: EXTRA_BASE + extra.id,
        dwTypeData: PWSTR(label.as_mut_ptr()),
        ..Default::default()
    };
    if !extra.enabled {
        mii.fState |= MFS_DISABLED;
    }
    if extra.checked {
        mii.fState |= MFS_CHECKED;
    }
    if let Some(bmp) = extra.swatch.and_then(swatch) {
        mii.fMask |= MIIM_BITMAP;
        mii.hbmpItem = bmp;
    }
    // SAFETY: a live menu of this thread; the label outlives the call (Windows copies it);
    // a submenu made here becomes the row's and is destroyed with the menu.
    // https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-insertmenuitemw
    unsafe {
        if !extra.children.is_empty()
            && let Ok(sub) = CreatePopupMenu()
        {
            for (k, child) in extra.children.iter().enumerate() {
                insert_extra(sub, k as u32, child, own);
            }
            mii.fMask |= MIIM_SUBMENU;
            mii.hSubMenu = sub;
            own.push(sub.0 as isize);
        }
        let _ = InsertMenuItemW(hmenu, pos, true, &mii);
    }
}

/// Where the mouse pointer is, in screen pixels: where a menu asked from the keyboard opens
/// when the view gave no place. `(0, 0)` if Windows does not say.
pub fn cursor_pos() -> (i32, i32) {
    let mut at = windows::Win32::Foundation::POINT::default();
    // SAFETY: writes the pointer's place into a POINT of ours.
    // https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-getcursorpos
    match unsafe { windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut at) } {
        Ok(()) => (at.x, at.y),
        Err(_) => (0, 0),
    }
}

/// Opens `target`'s menu, with Hold's `extras`, at `screen` (screen pixels) and runs what is
/// chosen: a shell command is invoked here, Hold's rows come back as
/// [`MenuOutcome::Custom`]. Blocks until the menu closes.
///
/// Call on a menu thread (`sta::run_menu`) with its hidden window as `owner`: the menu's
/// messages go to that window, where [`MENU_HOOK`] hands them to the shell. `window` is
/// Hold's window, given the foreground back when the menu closes (the menu takes it for its
/// owner, or it would not close on a click elsewhere).
pub fn show(
    owner: HWND,
    window: Option<HWND>,
    target: &ShellTarget,
    screen: (i32, i32),
    extended: bool,
    extras: &[ExtraItem],
) -> anyhow::Result<MenuOutcome> {
    let Prepared {
        cm,
        site,
        hmenu,
        own_submenus,
    } = prepare(owner, target, extended, extras)?;
    let cm2: Option<IContextMenu2> = cm.cast().ok();
    let cm3: Option<IContextMenu3> = cm.cast().ok();
    MENU_HOOK.with(|h| {
        *h.borrow_mut() = Some(Box::new(
            move |msg: u32, wp: WPARAM, lp: LPARAM| -> Option<LRESULT> {
                match msg {
                    // (Hold's own submenus are Hold's: the shell is not asked to fill them)
                    WM_INITMENUPOPUP if own_submenus.contains(&(wp.0 as isize)) => None,
                    WM_INITMENUPOPUP | WM_DRAWITEM | WM_MEASUREITEM | WM_MENUCHAR => {
                        // SAFETY: the menu's own messages, handed to the shell that owns its
                        // rows, on this thread.
                        // https://learn.microsoft.com/windows/win32/api/shobjidl_core/nf-shobjidl_core-icontextmenu3-handlemenumsg2
                        unsafe {
                            if let Some(c3) = &cm3 {
                                let mut res = LRESULT(0);
                                if c3.HandleMenuMsg2(msg, wp, lp, Some(&mut res)).is_ok() {
                                    return Some(res);
                                }
                            } else if let Some(c2) = &cm2
                                && c2.HandleMenuMsg(msg, wp, lp).is_ok()
                            {
                                return Some(LRESULT(0));
                            }
                        }
                        None
                    }
                    _ => None,
                }
            },
        ));
    });
    let id = track(owner, window, hmenu, screen);
    MENU_HOOK.with(|h| *h.borrow_mut() = None);
    let result = if id == 0 {
        Ok(MenuOutcome::Dismissed)
    } else if id >= EXTRA_BASE {
        Ok(MenuOutcome::Custom(id - EXTRA_BASE))
    } else {
        let items = target_items(target);
        invoke_offset(
            owner,
            &cm,
            working_dir(target).as_deref(),
            &items,
            id - 1,
            screen,
            !extras.is_empty(),
        )
    };
    // SAFETY: the menu made by `prepare`, destroyed once; the site is cleared before the
    // menu's object goes.
    unsafe {
        let _ = DestroyMenu(hmenu);
    }
    drop(site);
    // (submenus filled while it was open, and the command itself, may have loaded more)
    crate::extpin::pin_loaded();
    result
}

/// Opens `hmenu` at `screen` and waits until it closes: the command chosen, 0 for none.
fn track(owner: HWND, window: Option<HWND>, hmenu: HMENU, screen: (i32, i32)) -> u32 {
    crate::menu_theme::apply();
    // SAFETY: `owner` is this thread's window and `hmenu` this thread's menu, which the caller
    // destroys once it is closed; the posted WM_NULL makes the menu close properly
    // (TrackPopupMenu's remarks).
    // https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-trackpopupmenuex
    let cmd = unsafe {
        let _ = SetForegroundWindow(owner);
        // (the menu's own loop pumps this thread's messages: not a stuck thread)
        let cmd = crate::sta::idle_while(owner, || {
            TrackPopupMenuEx(
                hmenu,
                (TPM_RETURNCMD | TPM_RIGHTBUTTON).0,
                screen.0,
                screen.1,
                owner,
                None,
            )
        });
        let _ = PostMessageW(Some(owner), WM_NULL, WPARAM(0), LPARAM(0));
        if let Some(w) = window {
            let _ = SetForegroundWindow(w);
        }
        cmd
    };
    cmd.0 as u32
}

/// Opens a menu of Hold's `extras` alone at `screen` (screen pixels): nothing of the shell's is
/// asked for or shown, and no path is needed (an archive's inside). Blocks until it closes. Call
/// it as [`show`].
pub fn show_own(
    owner: HWND,
    window: Option<HWND>,
    screen: (i32, i32),
    extras: &[ExtraItem],
) -> anyhow::Result<MenuOutcome> {
    let hmenu = own_menu(extras)?;
    let id = track(owner, window, hmenu, screen);
    // SAFETY: the menu made just above, destroyed once with its submenus.
    // https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-destroymenu
    unsafe {
        let _ = DestroyMenu(hmenu);
    }
    Ok(match id.checked_sub(EXTRA_BASE) {
        Some(id) => MenuOutcome::Custom(id),
        None => MenuOutcome::Dismissed,
    })
}

/// A menu of `extras` alone, laid out as among Windows' rows. The caller destroys it.
fn own_menu(extras: &[ExtraItem]) -> anyhow::Result<HMENU> {
    // SAFETY: a fresh menu of this thread, whose rows go in at their final positions.
    // https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-createpopupmenu
    unsafe {
        let hmenu = CreatePopupMenu()?;
        let mut submenus = Vec::new();
        for (pos, slot) in layout(&[], extras).slots.iter().enumerate() {
            match *slot {
                Slot::Windows(_) => {}
                Slot::Separator => insert_separator(hmenu, pos as u32),
                Slot::Extra(i) => insert_extra(hmenu, pos as u32, &extras[i], &mut submenus),
            }
        }
        Ok(hmenu)
    }
}

#[cfg(test)]
mod tests;
