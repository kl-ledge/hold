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
            "navigate",
            "cancel_edit",
            "tab_select",
            "tab_close",
            "tab_lock",
            "drive_open",
        ]),
    ))
    .expect("failed to run the Tauri build script");
}
