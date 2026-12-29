//! The operations (lot 3): the operation windows (Copier, Supprimer, Nouveau dossier…), the
//! rename in the list, the copies window's buttons and the questions' answers. The keys
//! (F5, F8, Ctrl Z…) go through `act`.

use hold_core::archive::Password;
use hold_core::listing::TabId;
use hold_core::ops::pack::with_format;
use hold_core::ops::view::{CutId, OpsWindow};
use hold_core::ops::{OnConflict, OpId, PackFormat};
use hold_core::state::{
    ConflictChoice, Effects, MenuAt, ReplaceChoice, RoomChoice, SendBackChoice,
};
use tauri::{AppHandle, WebviewWindow};

use super::hub;

/// The main button of the operation window open (Enter): `text` is its field (`""` without
/// one), `on_conflict` « Si un fichier existe », `queued` « File d'attente » (F2), `shown`
/// the window's `shown` as the view drew it. A refusal keeps the window open with its
/// sentence; a window that says something else since stays open; otherwise the operation
/// starts.
#[tauri::command]
pub fn dialog_submit(
    app: AppHandle,
    text: String,
    on_conflict: OnConflict,
    queued: bool,
    shown: u64,
) {
    hub(&app).intent(move |core| core.dialog_submit(&text, on_conflict, queued, shown));
}

/// The text or the choice of the operation window drawn with `shown` changed since its main button
/// was pressed: what that press asked does not start.
#[tauri::command]
pub fn dialog_edited(app: AppHandle, shown: u64) {
    hub(&app).intent(move |core| {
        core.dialog_edited(shown);
        Effects::default()
    });
}

/// « Garder les sous-dossiers » checked or not in the Copy or Move window drawn with `shown`,
/// opened from a flat view.
#[tauri::command]
pub fn dialog_keep(app: AppHandle, shown: u64, keep: bool) {
    hub(&app).intent(move |core| {
        core.dialog_keep(shown, keep);
        Effects::default()
    });
}

/// Another format chosen in the « Compresser » window drawn with `shown`, whose field holds `text`.
/// Gives what the field is to hold: the same name, with the format's extension.
#[tauri::command]
pub fn dialog_format(app: AppHandle, shown: u64, text: String, format: PackFormat) -> String {
    let named = with_format(&text, format);
    hub(&app).intent(move |core| {
        core.dialog_format(shown, &text, format);
        Effects::default()
    });
    named
}

/// Escape, « Annuler », « Continuer les copies »: the window closes, nothing is done; what waited
/// for a password is given up. `shown`: the window it was pressed in.
#[tauri::command]
pub fn dialog_cancel(app: AppHandle, shown: u64) {
    hub(&app).intent(move |core| core.dialog_cancel(shown));
}

/// The main button of the password window (Enter), drawn with `shown`: `password` is tried on its
/// archive. It is written nowhere: neither here, nor in the log, nor in what goes back to the view.
#[tauri::command]
pub fn password_submit(app: AppHandle, shown: u64, password: Password) {
    hub(&app).intent(move |core| core.password_submit(shown, password));
}

/// « Se connecter » in the account window (Enter), drawn with `shown`: Windows connects to the
/// server as `user`, and keeps the password if `remember`. It is written nowhere here.
#[tauri::command]
pub fn account_submit(
    app: AppHandle,
    shown: u64,
    user: String,
    password: Password,
    remember: bool,
) {
    hub(&app).intent(move |core| core.account_submit(shown, &user, password, remember));
}

/// The account window's main button while Windows already holds another account on that server
/// (Enter): Hold's own access is closed and the account tried again with `password`, the field's,
/// or the tab reads with the account already connected. The password is written nowhere here.
#[tauri::command]
pub fn account_conflict_accept(app: AppHandle, shown: u64, password: Password) {
    hub(&app).intent(move |core| core.account_conflict_accept(shown, password));
}

/// Enter in tab `tab`'s rename field (`next`: Tab, which then renames the next row).
#[tauri::command]
pub fn rename_commit(app: AppHandle, tab: TabId, text: String, next: bool) {
    hub(&app).intent(move |core| core.rename_commit(tab, &text, next));
}

/// Escape, a click elsewhere: tab `tab`'s rename field closes, the name stays.
#[tauri::command]
pub fn rename_cancel(app: AppHandle, tab: TabId) {
    hub(&app).intent(move |core| {
        core.rename_cancel(tab);
        Effects::default()
    });
}

/// « Pause » on operation `id`'s card.
#[tauri::command]
pub fn op_pause(app: AppHandle, id: OpId) {
    hub(&app).intent(move |core| core.op_pause(id));
}

/// « Reprendre » on operation `id`'s card.
#[tauri::command]
pub fn op_resume(app: AppHandle, id: OpId) {
    hub(&app).intent(move |core| core.op_resume(id));
}

/// « Annuler » on operation `id`'s card: a waiting one leaves the queue, one under way
/// stops, what it did staying.
#[tauri::command]
pub fn op_cancel(app: AppHandle, id: OpId) {
    hub(&app).intent(move |core| core.op_cancel(id));
}

/// « Reprendre » on cut copy `id`'s card (lot 8): it carries on as an operation of its own.
#[tauri::command]
pub fn cut_resume(app: AppHandle, id: CutId) {
    hub(&app).intent(move |core| core.cut_resume(id));
}

/// « Abandonner » on cut copy `id`'s card: forgotten, what it copied staying.
#[tauri::command]
pub fn cut_discard(app: AppHandle, id: CutId) {
    hub(&app).intent(move |core| core.cut_discard(id));
}

/// « Fermer » on operation `id`'s card in error.
#[tauri::command]
pub fn op_dismiss(app: AppHandle, id: OpId) {
    hub(&app).intent(move |core| {
        core.op_dismiss(id);
        Effects::default()
    });
}

/// « Réduire dans la barre de titre » (`minimized`), Escape in the copies window, a click on
/// the title bar's indicator (`open`).
#[tauri::command]
pub fn ops_window(app: AppHandle, window: OpsWindow) {
    hub(&app).intent(move |core| {
        core.ops_window(window);
        Effects::default()
    });
}

/// A button of « Ce nom existe déjà » for the conflict shown, `at` in the list of operation `op`;
/// `all` is the box « Faire de même pour les … autres conflits ».
#[tauri::command]
pub fn answer_conflict(app: AppHandle, op: OpId, at: usize, choice: ConflictChoice, all: bool) {
    hub(&app).intent(move |core| core.answer_conflict(op, at, choice, all));
}

/// A button of « Pas assez de place » for operation `op`: `None` is « Annuler la copie ».
#[tauri::command]
pub fn answer_room(app: AppHandle, op: OpId, choice: Option<RoomChoice>) {
    hub(&app).intent(move |core| core.answer_room(op, choice));
}

/// A button of « Renvoyer nginx.conf → vps-prod » for the send back `op` (F4 on a server's
/// file): `None` is « Annuler », which sends nothing.
#[tauri::command]
pub fn answer_send_back(app: AppHandle, op: OpId, choice: Option<SendBackChoice>) {
    hub(&app).intent(move |core| core.answer_send_back(op, choice));
}

/// A button of « Remplacer sur … » for operation `op`: `choice`, or `None` for « Annuler »;
/// `dont_ask`, the box « Ne plus demander … » of a send back of F4.
#[tauri::command]
pub fn answer_replace_confirm(
    app: AppHandle,
    op: OpId,
    choice: Option<ReplaceChoice>,
    dont_ask: bool,
) {
    hub(&app).intent(move |core| core.answer_replace_confirm(op, choice, dont_ask));
}

/// A button of « Données annexes perdues » for operation `op`: « Déplacer quand même » (`anyway`),
/// or « Annuler ».
#[tauri::command]
pub fn answer_streams(app: AppHandle, op: OpId, anyway: bool) {
    hub(&app).intent(move |core| core.answer_streams(op, anyway));
}

/// « Renvoyer… » on « Modifications non renvoyées »'s item `id` (PR 8b2): through the server's
/// check, as a save's send.
#[tauri::command]
pub fn unsent_send(app: AppHandle, id: String) {
    hub(&app).intent(move |core| core.unsent_send(&id));
}

/// « Ouvrir la copie » (an edition), « Ouvrir le dossier » (a folder without a journal).
#[tauri::command]
pub fn unsent_open(app: AppHandle, id: String) {
    hub(&app).intent(move |core| core.unsent_open(&id));
}

/// « Ouvrir le dossier »: the edition's folder in the active pane.
#[tauri::command]
pub fn unsent_open_folder(app: AppHandle, id: String) {
    hub(&app).intent(move |core| core.unsent_open_folder(&id));
}

/// « Abandonner… », « Supprimer le dossier… »: the confirmation only.
#[tauri::command]
pub fn unsent_abandon(app: AppHandle, id: String) {
    hub(&app).intent(move |core| core.unsent_abandon(&id));
}

/// The confirmation's answer: « Abandonner » or « Supprimer » (`confirmed`), « Annuler ».
#[tauri::command]
pub fn answer_unsent_abandon(app: AppHandle, id: String, confirmed: bool) {
    hub(&app).intent(move |core| core.answer_unsent_abandon(&id, confirmed));
}

/// « Garder pour plus tard »: this item only.
#[tauri::command]
pub fn unsent_later(app: AppHandle, id: String) {
    hub(&app).intent(move |core| core.unsent_later(&id));
}

/// The window's cross, or Escape: this item and all the next ones.
#[tauri::command]
pub fn unsent_later_all(app: AppHandle) {
    hub(&app).intent(|core| core.unsent_later_all());
}

/// Paramètres › « Anciens fichiers gardés »: « Supprimer… » (one id) and « Supprimer les 3
/// anciens… » (a server's ids): the « Supprimer définitivement » window with the server's limit
/// (PR 8b3).
#[tauri::command]
pub fn kept_old_delete(app: AppHandle, ids: Vec<String>) {
    hub(&app).intent(move |core| core.kept_old_delete(&ids));
}

/// « Ouvrir le dossier » of an old file kept: its server's folder in the active pane.
#[tauri::command]
pub fn kept_old_open_folder(app: AppHandle, id: String) {
    hub(&app).intent(move |core| core.kept_old_open_folder(&id));
}

/// A finished card's « Supprimer les sources sur vps-prod… » (`sources`), « Supprimer
/// l'ancien… » (`olds`): the « Supprimer définitivement » window with the server's limit.
#[tauri::command]
pub fn op_delete_kept(app: AppHandle, op: OpId, kind: hold_core::ops::view::KeptKind) {
    hub(&app).intent(move |core| core.op_delete_kept(op, kind));
}

/// The question at closing (PR 8b3, one window for all the copies): « Tout renvoyer » (`send`),
/// « Garder les copies » (`keep`, also Escape and the cross), « Abandonner les changements… »
/// (`abandon`, then its confirmation).
#[tauri::command]
pub fn answer_close_unsent(app: AppHandle, choice: hold_core::state::CloseChoice) {
    hub(&app).intent(move |core| core.answer_close_unsent(choice));
}

/// The confirmation of « Abandonner les changements »: confirmed, or « Annuler », back to the
/// question.
#[tauri::command]
pub fn answer_close_unsent_abandon(app: AppHandle, confirmed: bool) {
    hub(&app).intent(move |core| core.answer_close_unsent_abandon(confirmed));
}

/// The view shows the question at closing (PR 9, at its start): from now on, closing with a
/// copy of F4 not sent asks it; until then Hold closes as before.
#[tauri::command]
pub fn close_unsent_shown(app: AppHandle) {
    hub(&app).intent(|core| core.close_unsent_shown());
}

/// A right-click on tab `tab`'s list drawn at `generation` (`at`: a row, under the rows), or
/// Shift F10 and the menu key (`selection`), at `x`, `y` in the page's pixels: the menu opens
/// there, in screen pixels (a row's or the pointer's place).
#[tauri::command]
pub fn context_menu(
    app: AppHandle,
    window: WebviewWindow,
    tab: TabId,
    generation: u64,
    at: MenuAt,
    x: f64,
    y: f64,
) {
    let screen = match (window.inner_position(), window.scale_factor()) {
        (Ok(origin), Ok(scale)) => Some(screen_point(origin.x, origin.y, scale, x, y)),
        _ => None,
    };
    hub(&app).intent(move |core| core.context_menu(tab, generation, at, screen));
}

/// The page's point `x`, `y` (CSS pixels) on the screen, the page's top left being at
/// `left`, `top` (screen pixels) with `scale` device pixels a CSS pixel.
fn screen_point(left: i32, top: i32, scale: f64, x: f64, y: f64) -> (i32, i32) {
    (
        left + (x * scale).round() as i32,
        top + (y * scale).round() as i32,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_point_is_put_on_the_screen_at_the_window_s_scale() {
        assert_eq!(screen_point(100, 50, 1.5, 10.0, 20.0), (115, 80));
        assert_eq!(screen_point(-1920, 0, 1.0, 3.4, 0.0), (-1917, 0));
    }
}
