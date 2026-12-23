//! Archives made by the tests, honest or hostile: written member by member, names as given.

use super::*;

/// A member's name and content; a name ending in `/` is a folder.
pub(super) type Item<'a> = (&'a str, &'a [u8]);

/// One archive name of every kind that holds several members.
pub(super) const SEVERAL: [&str; 9] = [
    "x.zip",
    "x.7z",
    "x.rar",
    "x.tar",
    "x.tar.gz",
    "x.tar.zst",
    "x.tar.xz",
    "x.tar.bz2",
    "x.iso",
];

/// And of every kind that holds one.
pub(super) const ONE: [&str; 4] = ["a.txt.gz", "a.txt.xz", "a.txt.zst", "a.txt.bz2"];

/// Writes `items` into the archive `path`, whose name says the kind.
pub(super) fn archive(path: &Path, items: &[Item]) -> PathBuf {
    let bytes = match kind_of_name(&path.file_name().unwrap().to_string_lossy()).unwrap() {
        Kind::Zip => zip(items, None),
        Kind::SevenZ => sevenz(items, None),
        Kind::Rar => {
            let items: Vec<_> = items.iter().map(|&(n, d)| rar_item(n, d)).collect();
            rar::fixture::volume(&items, 0, false)
        }
        Kind::Tar => tar(items),
        Kind::TarGz | Kind::Gz => gz(&stream(path, items)),
        Kind::TarZst | Kind::Zst => zst(&stream(path, items)),
        Kind::TarXz | Kind::Xz => hold_tests::xz(&stream(path, items)),
        Kind::TarBz2 | Kind::Bz2 => hold_tests::bz2(&stream(path, items)),
        Kind::Iso => return iso(path, items),
    };
    fs::write(path, bytes).unwrap();
    path.to_path_buf()
}

/// What a compressed stream holds: a tar, or the only file.
fn stream(path: &Path, items: &[Item]) -> Vec<u8> {
    if path.to_string_lossy().contains(".tar.") {
        tar(items)
    } else {
        items[0].1.to_vec()
    }
}

pub(super) fn rar_item<'a>(name: &'a str, data: &'a [u8]) -> rar::fixture::Item<'a> {
    match name.strip_suffix('/') {
        Some(dir) => rar::fixture::Item::Dir(dir),
        None => rar::fixture::Item::File(name, data),
    }
}

/// Stored, so that a byte of a member is a byte of the archive.
pub(super) fn zip(items: &[Item], password: Option<&str>) -> Vec<u8> {
    let mut zw = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, data) in items {
        let mut o = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        if let Some(p) = password {
            o = o.with_aes_encryption(zip::AesMode::Aes256, p);
        }
        if name.ends_with('/') {
            zw.add_directory(*name, o).unwrap();
        } else {
            zw.start_file(*name, o).unwrap();
            zw.write_all(data).unwrap();
        }
    }
    zw.finish().unwrap().into_inner()
}

/// Stored too, one block for each file.
pub(super) fn sevenz(items: &[Item], password: Option<&str>) -> Vec<u8> {
    let mut sw = sevenz_rust2::ArchiveWriter::new(std::io::Cursor::new(Vec::new())).unwrap();
    sw.set_content_methods(sz_content_methods(0, password, false, None));
    sw.set_encrypt_header(false);
    for (name, data) in items {
        match name.strip_suffix('/') {
            Some(dir) => {
                sw.push_archive_entry::<&[u8]>(sevenz_rust2::ArchiveEntry::new_directory(dir), None)
            }
            None => sw.push_archive_entry(sevenz_rust2::ArchiveEntry::new_file(name), Some(*data)),
        }
        .unwrap();
    }
    sw.finish().unwrap().into_inner()
}

pub(super) fn tar_header(name: &str, kind: tar::EntryType, size: usize) -> tar::Header {
    let mut h = tar::Header::new_gnu();
    h.as_old_mut().name[..name.len()].copy_from_slice(name.as_bytes());
    h.set_entry_type(kind);
    h.set_size(size as u64);
    h.set_mode(0o644);
    h.set_cksum();
    h
}

pub(super) fn tar(items: &[Item]) -> Vec<u8> {
    let mut tb = tar::Builder::new(Vec::new());
    for (name, data) in items {
        let kind = if name.ends_with('/') {
            tar::EntryType::Directory
        } else {
            tar::EntryType::Regular
        };
        tb.append(&tar_header(name, kind, data.len()), *data)
            .unwrap();
    }
    tb.into_inner().unwrap()
}

pub(super) fn gz(data: &[u8]) -> Vec<u8> {
    let mut e = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    e.write_all(data).unwrap();
    e.finish().unwrap()
}

/// With its checksum, as the zstd program writes it.
pub(super) fn zst(data: &[u8]) -> Vec<u8> {
    let mut e = zstd::Encoder::new(Vec::new(), 1).unwrap();
    e.include_checksum(true).unwrap();
    e.write_all(data).unwrap();
    e.finish().unwrap()
}

fn iso(path: &Path, items: &[Item]) -> PathBuf {
    use hadris_fs::{Content, Node, Tree};
    let mut tree = Tree::new();
    for (name, data) in items {
        match name.strip_suffix('/') {
            // (refused when its files made it already)
            Some(dir) => {
                let _ = tree.insert(dir, Node::dir());
            }
            None => {
                let content = Content::bytes(data.to_vec());
                tree.insert(name, Node::file(content)).unwrap();
            }
        }
    }
    let file = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(true)
        .open(path)
        .unwrap();
    hadris_iso::sync::write(
        hadris_storage::host::FileDevice::new(file).unwrap(),
        &tree,
        &hadris_iso::IsoOptions::default().with_joliet(),
    )
    .unwrap();
    path.to_path_buf()
}

/// Bytes that no format packs, always the same for a `seed`.
pub(super) fn noise(seed: u32, len: usize) -> Vec<u8> {
    let mut x = seed.wrapping_mul(2_654_435_761) | 1;
    (0..len)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            x as u8
        })
        .collect()
}

/// Where `needle` is in `bytes`.
pub(super) fn find(bytes: &[u8], needle: &[u8]) -> usize {
    bytes
        .windows(needle.len())
        .position(|w| w == needle)
        .expect("the bytes are there")
}
