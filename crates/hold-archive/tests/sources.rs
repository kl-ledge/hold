//! rustyfiles writes its messages in Turkish: none of them may stay in Hold's copy.

use std::path::{Path, PathBuf};

/// Every source of the crate but its unit tests, whose Turkish file names are test data.
fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if path.is_dir() {
            sources(&path, out);
        } else if name.ends_with(".rs") && name != "tests.rs" && !name.ends_with("_tests.rs") {
            out.push(path);
        }
    }
}

#[test]
fn no_turkish_text_left() {
    let mut files = Vec::new();
    sources(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut files,
    );
    assert!(files.len() > 10, "{files:?}");
    let letters = ['ı', 'ş', 'ğ', 'İ', 'Ş', 'Ğ'];
    // (words upstream uses that have none of these letters)
    let words = ["iptal", "negatif", "konum", "Eklenemedi", "eklenemedi"];
    let mut left = Vec::new();
    for file in &files {
        for (i, line) in std::fs::read_to_string(file).unwrap().lines().enumerate() {
            if line.contains(letters) || words.iter().any(|w| line.contains(w)) {
                left.push(format!("{}:{}: {}", file.display(), i + 1, line.trim()));
            }
        }
    }
    assert!(left.is_empty(), "{}", left.join("\n"));
}
