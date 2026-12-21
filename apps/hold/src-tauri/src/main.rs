//! Hold application entry point.
//!
//! The window is created by code, not by configuration (`"windows": []`), so that
//! Hold decides its frame and backdrop before it shows. A debug build runs under its
//! own identifier ([`startup::identifier`]), beside an installed Hold.

#![warn(missing_docs)]
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod startup;
mod window;

fn main() {
    let mut context = tauri::generate_context!();
    let identifier = startup::identifier(&context.config().identifier, cfg!(debug_assertions));
    context.config_mut().identifier = identifier;
    tauri::Builder::default()
        .setup(|app| {
            window::create_main(app.handle())?;
            Ok(())
        })
        .run(context)
        .expect("failed to run Hold");
}
