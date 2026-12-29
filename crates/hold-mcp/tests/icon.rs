//! hold-mcp.exe carries Hold's icon.
#![cfg(windows)]

#[test]
fn the_program_carries_holds_icon() {
    let ico = include_bytes!("../../../apps/hold/src-tauri/icons/icon.ico");
    let exe = std::fs::read(env!("CARGO_BIN_EXE_hold-mcp")).unwrap();
    // (an .ico: a header of 6 bytes, then 16 per image, its size at 8 and its place at 12; the
    // resource compiler copies each image as it is, near the end of the program)
    let count = usize::from(u16::from_le_bytes([ico[4], ico[5]]));
    assert!(count > 0);
    for entry in ico[6..].as_chunks::<16>().0.iter().take(count) {
        let number = |at: usize| u32::from_le_bytes(entry[at..at + 4].try_into().unwrap()) as usize;
        let image = &ico[number(12)..number(12) + number(8)];
        assert!(
            exe.windows(image.len()).rev().any(|part| part == image),
            "an image of {} bytes is missing",
            image.len()
        );
    }
}
