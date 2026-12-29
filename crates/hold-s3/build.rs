//! Hold's icon and name in hold-s3.exe, for Explorer and the Task Manager.

use std::path::Path;

fn main() {
    let icon =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/hold/src-tauri/icons/icon.ico");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed={}", icon.display());
    if std::env::var_os("CARGO_CFG_WINDOWS").is_none() {
        return;
    }
    tauri_winres::WindowsResource::new()
        .set_icon(icon.to_str().expect("the path of the icon is not UTF-8"))
        .set("ProductName", "Hold")
        .set("FileDescription", "Hold (S3)")
        .compile()
        .expect("the resources of hold-s3.exe did not compile");
}
