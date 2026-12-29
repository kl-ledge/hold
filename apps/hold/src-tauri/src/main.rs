//! Hold application entry point.
//!
//! The window is created by code, not by configuration (`"windows": []`), so that
//! Hold decides its frame and background before it shows. A debug build runs under its
//! own identifier ([`startup::identifier`]), beside an installed Hold.

#![warn(missing_docs)]
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod agents;
mod app;
mod clips;
mod commands;
mod drop_in;
mod icons;
mod instance;
mod once;
mod publish;
mod settings_window;
mod startup;
#[cfg(debug_assertions)]
mod test_env;
mod update;
mod view;
mod window;

use hold_core::open_request::OpenRequest;

fn main() {
    #[cfg(debug_assertions)]
    if test_env::start_again() {
        return;
    }
    let started = std::time::Instant::now();
    let mut context = tauri::generate_context!();
    let identifier = startup::identifier(&context.config().identifier, cfg!(debug_assertions));
    let asked = instance::asked();
    let background = asked == OpenRequest::Background;
    // (started for an agent where the person would not see it, or with rights they did not give)
    if background && let Some(why) = agents::out_of_place() {
        return agents::serve_nobody(&identifier, why);
    }
    instance::wait_for_previous_exit(&identifier);
    if background && let Some(why) = app::no_use_for_agents(app::settings_file().as_deref()) {
        return agents::serve_nobody(&identifier, why);
    }
    context.config_mut().identifier = identifier;
    tauri::Builder::default()
        // (first, so that a second launch ends before anything else starts)
        .plugin(tauri_plugin_single_instance::init(|app, args, cwd| {
            instance::on_second_launch(app, args, &cwd);
        }))
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_dialog::init())
        .register_asynchronous_uri_scheme_protocol(icons::SCHEME, icons::handle)
        .register_asynchronous_uri_scheme_protocol(view::SCHEME, view::handle)
        .invoke_handler(once::once(tauri::generate_handler![
            commands::get_snapshot,
            commands::rows::rows,
            commands::act::act,
            commands::act::cursor_to,
            commands::act::open_row,
            commands::act::sort_by,
            commands::act::mark_row,
            commands::act::mark_range,
            commands::act::drag_mark,
            commands::act::drag_mark_end,
            commands::act::mark_mask,
            commands::act::end_mark_run,
            commands::navigate::navigate,
            commands::navigate::cancel_edit,
            commands::line::run_command,
            commands::line::complete,
            commands::line::command_history,
            commands::tabs::tab_select,
            commands::tabs::tab_close,
            commands::tabs::tab_open,
            commands::tabs::tab_lock,
            commands::drives::drive_open,
            commands::remote::connection_open,
            commands::remote::connection_open_tab,
            commands::remote::connection_delete_question,
            commands::remote::connection_delete_forget,
            commands::remote::connection_delete,
            commands::remote::connection_form,
            commands::remote::s3_profiles,
            commands::remote::s3_bucket_region,
            commands::remote::connection_create,
            commands::remote::connection_apply,
            commands::remote::connection_server_kept,
            commands::remote::connection_duplicate,
            commands::remote::connection_move,
            commands::remote::connection_place,
            commands::remote::connection_folder_create,
            commands::remote::connection_folder_rename,
            commands::remote::connection_folder_move,
            commands::remote::connection_folder_remove,
            commands::remote::connection_test,
            commands::remote::connection_test_clear,
            commands::bastions::connection_route,
            commands::bastions::bastion_route,
            commands::bastions::bastion_form,
            commands::bastions::bastion_create,
            commands::bastions::bastion_create_from,
            commands::bastions::bastion_apply,
            commands::bastions::bastion_delete_question,
            commands::bastions::bastion_delete,
            commands::bastions::bastion_test,
            commands::bastions::bastion_test_answer,
            commands::bastions::bastion_test_clear,
            commands::remote::settings_go_connections,
            commands::remote::settings_went,
            commands::remote::remote_cancel,
            commands::remote::remote_submit,
            commands::remote::remote_trust,
            commands::remote::remote_leave,
            commands::remote::remote_reconnect,
            commands::remote::alert_retry,
            commands::favorites::favorite_open,
            commands::favorites::favorite_add,
            commands::favorites::favorite_remove,
            commands::jumps::history_go,
            commands::jumps::quick_jump,
            commands::jumps::quick_filter,
            commands::update::check_for_update,
            commands::update::install_update,
            commands::whats_new::whats_new_close,
            commands::ops::dialog_submit,
            commands::ops::dialog_edited,
            commands::ops::dialog_format,
            commands::ops::dialog_keep,
            commands::ops::dialog_cancel,
            commands::ops::password_submit,
            commands::ops::account_submit,
            commands::ops::account_conflict_accept,
            commands::ops::rename_commit,
            commands::ops::rename_cancel,
            commands::ops::op_pause,
            commands::ops::op_resume,
            commands::ops::op_cancel,
            commands::ops::op_dismiss,
            commands::ops::cut_resume,
            commands::ops::cut_discard,
            commands::ops::ops_window,
            commands::ops::answer_conflict,
            commands::ops::answer_room,
            commands::ops::answer_send_back,
            commands::ops::answer_streams,
            commands::ops::answer_replace_confirm,
            commands::ops::unsent_send,
            commands::ops::unsent_open,
            commands::ops::unsent_open_folder,
            commands::ops::unsent_abandon,
            commands::ops::answer_unsent_abandon,
            commands::ops::unsent_later,
            commands::ops::unsent_later_all,
            commands::ops::kept_old_delete,
            commands::ops::kept_old_open_folder,
            commands::ops::op_delete_kept,
            commands::ops::answer_close_unsent,
            commands::ops::answer_close_unsent_abandon,
            commands::ops::close_unsent_shown,
            commands::ops::context_menu,
            commands::agents::agent_answer,
            commands::agents::agent_later,
            commands::agents::agent_approve,
            commands::agents::agent_show,
            commands::agents::agent_undo,
            commands::agents::agent_stop,
            commands::preview::preview_text,
            commands::preview::viewer_step,
            commands::preview::viewer_close,
            commands::preview::viewer_open,
            commands::search::search_text,
            commands::search::search_step,
            commands::search::search_pick,
            commands::search::search_open,
            commands::search::search_close,
            commands::search::search_leave,
            commands::search::search_forget,
            commands::search::index_add_drive,
            commands::search::index_retry,
            commands::search::advanced_start,
            commands::search::advanced_stop,
            commands::disk_usage::disk_usage_enter,
            commands::disk_usage::disk_usage_up,
            commands::disk_usage::disk_usage_open,
            commands::disk_usage::disk_usage_stop,
            commands::groups::group_by,
            commands::groups::group_toggle,
            commands::tags::tags_show,
            commands::tags::tag_toggle,
            commands::tags::tag_clear,
            commands::tags::tag_rename,
            commands::tags::tag_names,
            commands::tags::tag_orphans,
            commands::tags::tag_forget_orphans,
            commands::duplicates::duplicates_start,
            commands::duplicates::duplicates_stop,
            commands::duplicates::duplicates_close,
            commands::duplicates::duplicates_set_min,
            commands::duplicates::duplicates_toggle,
            commands::duplicates::duplicates_mark_all_but,
            commands::multi_rename::multi_rename_set,
            commands::multi_rename::multi_rename_confirm,
            commands::multi_rename::multi_rename_cancel,
            commands::multi_rename::multi_rename_lines,
            commands::palette::palette_close,
            commands::shortcuts::shortcut_run,
            commands::shortcuts::shortcut_form,
            commands::shortcuts::shortcut_close,
            commands::shortcuts::shortcut_edit,
            commands::shortcuts::shortcut_names,
            commands::shortcuts::shortcut_preview,
            commands::links::link_set_kind,
            commands::links::link_confirm,
            commands::links::link_cancel,
            commands::compare::compare_set,
            commands::compare::compare_run,
            commands::compare::compare_stop,
            commands::compare::compare_download,
            commands::compare::compare_way,
            commands::compare::compare_filter,
            commands::compare::compare_close,
            commands::compare::compare_sync,
            commands::compare::compare_sync_set,
            commands::compare::compare_sync_back,
            commands::compare::compare_set_paths,
            commands::compare::compare_sync_go,
            commands::compare::compare_mark,
            commands::compare::compare_view,
            commands::compare::compare_lines,
            commands::compare_files::compare_files_from_compare,
            commands::compare_files::compare_files_close,
            commands::compare_files::compare_files_next,
            commands::compare_files::compare_files_prev,
            commands::compare_files::compare_files_ignore_spaces,
            commands::compare_files::compare_files_take,
            commands::compare_files::compare_files_edit,
            commands::compare_files::compare_files_undo,
            commands::compare_files::compare_files_redo,
            commands::compare_files::compare_files_copy_to,
            commands::compare_files::compare_files_reload,
            commands::compare_files::compare_files_save,
            commands::compare_files::compare_files_lines,
            commands::dnd::drop_hint,
            commands::dnd::content_hint,
            commands::dnd::drop_files,
            commands::dnd::drop_content,
            commands::dnd::drag_out,
            commands::dnd::drag_keys,
            commands::dnd::drag_paths,
            commands::dnd::row_folder,
            commands::settings::settings_apply,
            commands::settings::settings_undo,
            commands::settings::ui_scale_step,
            commands::settings::favorite_edit,
            commands::settings::column_width,
            commands::settings::keymap_try,
            commands::settings::keymap_set,
            commands::settings::keymap_reset,
            commands::settings::keymap_drop_unread,
            commands::settings::keymap_scheme,
            commands::settings::keymap_export,
            commands::settings::keymap_preview,
            commands::settings::keymap_import,
            commands::settings::files_focus,
            commands::settings::settings_open_file,
            commands::settings::settings_show_backup,
            commands::settings::settings_save_now,
            commands::settings::settings_show_file,
        ]))
        .setup(move |app| {
            app::setup(app, started, asked)?;
            Ok(())
        })
        .build(context)
        .expect("failed to build Hold")
        // (the settings are written as the window closes, off its thread: see `app::setup`)
        .run(|app, event| {
            if let tauri::RunEvent::Exit = event {
                app::ending(app);
            }
        });
}
