fn main() {
    // Only the commands listed here may be granted to windows, through capabilities.
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(
        tauri_build::AppManifest::new().commands(&[
            "get_snapshot",
            "rows",
            "act",
            "cursor_to",
            "open_row",
            "sort_by",
            "mark_row",
            "mark_range",
            "mark_mask",
            "end_mark_run",
            "navigate",
            "cancel_edit",
            "run_command",
            "complete",
            "command_history",
            "tab_select",
            "tab_close",
            "tab_lock",
            "drive_open",
            "favorite_open",
            "favorite_add",
            "favorite_remove",
            "history_go",
            "quick_jump",
            "quick_filter",
            "check_for_update",
            "install_update",
        ]),
    ))
    .expect("failed to run the Tauri build script");
}
