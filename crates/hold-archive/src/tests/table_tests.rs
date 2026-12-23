//! The table, one member read, the test of an archive, and which files are archives.

use super::samples::*;
use super::*;
use crate::{Secret, Table, Watcher, check, opens_on_enter, read_member, sniff};

fn read(file: &Path) -> Table {
    Table::read(file, None, &|| false).unwrap()
}

/// A folder's items as `name size` (folders `name/`), sorted.
fn names(table: &Table, inner: &str) -> Vec<String> {
    let mut all: Vec<String> = table
        .children(inner)
        .unwrap_or_else(|| panic!("{inner} is a folder"))
        .into_iter()
        .map(|e| match e.is_dir {
            true => format!("{}/", e.path),
            false => format!("{} {}", e.path, e.size),
        })
        .collect();
    all.sort();
    all
}

pub(super) struct Quiet;
impl Watcher for Quiet {
    fn check(&self) -> Result<()> {
        Ok(())
    }
    fn progress(&self, _: u64, _: u64) {}
    fn replacing(&self, _: &Path) -> std::io::Result<()> {
        panic!("nothing is replaced")
    }
    fn wrote(&self, _: &Path, _: &Path) {
        panic!("nothing is written")
    }
}

const TREE: [Item; 4] = [
    ("photos/a.jpg", b"picture"),
    ("photos/2024/b.jpg", b"another"),
    ("vide/", b""),
    ("lisez.txt", b"bonjour"),
];

#[test]
fn lists() {
    let out = tmp("lists");
    for name in SEVERAL {
        let t = read(&archive(&out.join(name), &TREE));
        assert_eq!(t.kind, name.strip_prefix("x.").unwrap());
        assert_eq!(names(&t, ""), ["lisez.txt 7", "photos/", "vide/"], "{name}");
        // (no member of its own: implied by its files)
        assert_eq!(
            names(&t, "photos"),
            ["photos/2024/", "photos/a.jpg 7"],
            "{name}"
        );
        assert_eq!(names(&t, "photos/2024"), ["photos/2024/b.jpg 7"], "{name}");
        assert_eq!(names(&t, "vide"), [""; 0], "{name}");
        assert!(t.children("photos/a.jpg").is_none() && t.children("non").is_none());
        assert!(t.is_file("photos/a.jpg") && !t.is_file("photos") && !t.is_file("non"));
        assert_eq!((t.weight(""), t.weight("photos")), (21, 14), "{name}");
        assert_eq!((t.weight("lisez.txt"), t.weight("non")), (7, 0), "{name}");
        assert_eq!(t.counts(), (3, 3), "{name}");
        assert_eq!(t.single_root(), None, "{name}");
        // one folder at the root, alone
        let one = read(&archive(&out.join(name), &TREE[..2]));
        assert_eq!(one.single_root(), Some("photos"), "{name}");
    }
    for name in ONE {
        let t = read(&archive(&out.join(name), &[("a.txt", b"bonjour")]));
        assert_eq!(names(&t, ""), ["a.txt 7"], "{name}");
        assert_eq!(t.counts(), (0, 1), "{name}");
        assert_eq!(t.single_root(), Some("a.txt"), "{name}");
    }
    let _ = fs::remove_dir_all(&out);
}

#[test]
fn reads_one_member() {
    let out = tmp("reads-one");
    let big = noise(1, 700_000);
    let items: [Item; 3] = [("d/one", &big), ("d/two", b"deux"), ("d/three", &big)];
    for name in SEVERAL {
        let arch = archive(&out.join(name), &items);
        let get = |inner: &str, max| read_member(&arch, inner, max, None, &|| false);
        assert_eq!(get("d/two", 4).as_deref(), Ok(&b"deux"[..]), "{name}");
        assert!(get("d/three", 1 << 20).unwrap() == big, "{name}");
        // never more than asked, and never less without a word
        assert_eq!(get("d/two", 3), Err(ArchiveError::TooBig), "{name}");
        assert!(matches!(get("d/non", 9), Err(ArchiveError::Io(_))));
        assert!(matches!(get("d", 9), Err(ArchiveError::Io(_))), "{name}");
        let stop = read_member(&arch, "d/three", 1 << 20, None, &|| true);
        assert_eq!(stop, Err(ArchiveError::Cancelled), "{name}");
    }
    for name in ONE {
        let arch = archive(&out.join(name), &[("a.txt", &big)]);
        let got = read_member(&arch, "a.txt", 1 << 20, None, &|| false).unwrap();
        assert!(got == big, "{name}");
        let more = read_member(&arch, "a.txt", 1000, None, &|| false);
        assert_eq!(more, Err(ArchiveError::TooBig), "{name}");
    }
    let _ = fs::remove_dir_all(&out);
}

/// In a solid archive the members before the one wanted are decoded, and not given.
#[test]
fn reads_one_member_of_a_solid_archive() {
    let out = tmp("reads-solid");
    let files: Vec<(String, Vec<u8>)> = (0..9)
        .map(|i| (format!("d/f{i}"), noise(i, 5000)))
        .collect();
    let arch = solid_7z(&out, &files);
    let got = read_member(&arch, "d/f7", 5000, None, &|| false).unwrap();
    assert!(got == files[7].1);
    let vols = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/volumes");
    let got = read_member(
        &vols.join("vol-solid.rar"),
        "metin.txt",
        1 << 20,
        None,
        &|| false,
    );
    assert_eq!(got.unwrap(), fs::read(vols.join("src/metin.txt")).unwrap());
    let _ = fs::remove_dir_all(&out);
}

#[test]
fn check_finds_the_damaged_file() {
    let out = tmp("check");
    let bad = noise(7, 60_000);
    let items: [Item; 3] = [("d/un", b"1"), ("d/deux", &bad), ("d/trois", b"3")];
    for name in SEVERAL {
        let arch = archive(&out.join(name), &items);
        let ok = check(&arch, None, &Quiet).unwrap();
        assert_eq!((ok.files, ok.damaged.len()), (3, 0), "{name}");
        let mut bytes = fs::read(&arch).unwrap();
        if matches!(name, "x.tar" | "x.iso") {
            // (neither keeps a checksum of its files: only a missing part shows)
            let cut = find(&bytes, &bad[..32]) + 30_000;
            fs::write(&arch, &bytes[..cut]).unwrap();
            match check(&arch, None, &Quiet) {
                Ok(c) => assert!(!c.damaged.is_empty(), "{name}"),
                Err(e) => assert!(matches!(e, ArchiveError::Damaged(_)), "{name}: {e:?}"),
            }
            continue;
        }
        let at = match bytes.windows(32).position(|w| w == &bad[20_000..20_032]) {
            Some(at) => at,
            None => bytes.len() / 2,
        };
        bytes[at] ^= 0x10;
        fs::write(&arch, &bytes).unwrap();
        match check(&arch, None, &Quiet) {
            Ok(c) => {
                assert_eq!(c.damaged.len(), 1, "{name}: {:?}", c.damaged);
                assert_eq!(c.damaged[0].name, "d/deux", "{name}");
                assert!(!c.damaged[0].message.is_empty());
                if !name.contains(".tar") {
                    assert_eq!(c.files, 3, "{name}: the others are tested too");
                }
            }
            // (its table is only had by decoding all of it)
            Err(e) => assert!(
                name.contains(".tar.") && matches!(e, ArchiveError::Damaged(_)),
                "{name}: {e:?}"
            ),
        }
    }
    for name in ONE {
        let arch = archive(&out.join(name), &[("a.txt", &bad)]);
        assert_eq!(check(&arch, None, &Quiet).unwrap().files, 1, "{name}");
        let mut bytes = fs::read(&arch).unwrap();
        let at = bytes.len() / 2;
        bytes[at] ^= 0x10;
        fs::write(&arch, &bytes).unwrap();
        match check(&arch, None, &Quiet) {
            Ok(c) => assert_eq!(c.damaged[0].name, "a.txt", "{name}"),
            Err(e) => assert!(matches!(e, ArchiveError::Damaged(_)), "{name}: {e:?}"),
        }
    }
    let _ = fs::remove_dir_all(&out);
}

/// A member broken in a solid block: those after it that can still be read are.
#[test]
fn check_goes_on_in_a_solid_7z() {
    let out = tmp("check-solid");
    let mut sw = sevenz_rust2::ArchiveWriter::create(out.join("s.7z")).unwrap();
    sw.set_content_methods(vec![sevenz_rust2::EncoderMethod::COPY.into()]);
    let contents: Vec<Vec<u8>> = (0..5).map(|i| noise(i, 3000)).collect();
    let entries = (0..5)
        .map(|i| sevenz_rust2::ArchiveEntry::new_file(&format!("f{i}")))
        .collect();
    let readers = contents
        .iter()
        .map(|c| sevenz_rust2::SourceReader::from(&c[..]))
        .collect();
    sw.push_archive_entries(entries, readers).unwrap();
    sw.finish().unwrap();
    let mut bytes = fs::read(out.join("s.7z")).unwrap();
    let at = find(&bytes, &contents[2][..16]);
    bytes[at] ^= 1;
    fs::write(out.join("s.7z"), bytes).unwrap();
    let c = check(&out.join("s.7z"), None, &Quiet).unwrap();
    assert_eq!(c.files, 5);
    let damaged: Vec<_> = c.damaged.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(damaged, ["f2"]);
    let _ = fs::remove_dir_all(&out);
}

fn pw(p: &str) -> Secret {
    Secret::new(p)
}

#[test]
fn passwords_absent_wrong_and_right() {
    let out = tmp("passwords");
    let items: [Item; 2] = [("d/a.txt", b"secret text"), ("b.txt", b"other")];
    fs::write(out.join("x.zip"), zip(&items, Some("juste"))).unwrap();
    fs::write(out.join("x.7z"), sevenz(&items, Some("juste"))).unwrap();
    let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data");
    let rar5 = data.join("generated/enc-files.rar");
    let rar4 = data.join("rar4-enc.rar");
    let hidden = data.join("generated/enc-solid-headers.rar");
    let in4 = names(&read(&rar4), "")
        .iter()
        .filter_map(|n| n.rsplit_once(' '))
        .map(|(n, _)| n.to_string())
        .next()
        .unwrap();
    for (file, inner, right) in [
        (out.join("x.zip"), "d/a.txt", "juste"),
        (out.join("x.7z"), "d/a.txt", "juste"),
        (rar5, "a.txt", "şifre 123"),
        (rar4, in4.as_str(), "parola ✓ 123"),
    ] {
        // the names are there for all to read, the content is not
        let t = read(&file);
        assert!(t.is_file(inner), "{file:?}");
        let get = |p: Option<&Secret>| read_member(&file, inner, 1 << 20, p, &|| false);
        let test = |p: Option<&Secret>| check(&file, p, &Quiet).map(|c| c.damaged.len());
        for none in [None, Some(&pw(""))] {
            assert_eq!(get(none), Err(ArchiveError::PasswordNeeded), "{file:?}");
            assert_eq!(test(none), Err(ArchiveError::PasswordNeeded), "{file:?}");
        }
        let wrong = pw("faux");
        assert_eq!(get(Some(&wrong)), Err(ArchiveError::PasswordWrong));
        assert_eq!(test(Some(&wrong)), Err(ArchiveError::PasswordWrong));
        assert!(get(Some(&pw(right))).is_ok(), "{file:?}");
        assert_eq!(test(Some(&pw(right))), Ok(0), "{file:?}");
    }
    // names encrypted too: no table without it
    let table = |p: Option<&Secret>| Table::read(&hidden, p, &|| false).map(|t| t.counts().1);
    assert_eq!(table(None), Err(ArchiveError::PasswordNeeded));
    assert_eq!(table(Some(&pw("faux"))), Err(ArchiveError::PasswordWrong));
    assert_eq!(table(Some(&pw("şifre 123"))), Ok(3));
    let _ = fs::remove_dir_all(&out);
}

#[test]
fn a_secret_is_never_shown() {
    assert_eq!(format!("{:?}", pw("juste")), "***");
}

/// Two members of one name, or of names Windows does not tell apart, have one each.
#[test]
fn twins_all_show() {
    let out = tmp("twins");
    let arch = archive(
        &out.join("x.tar"),
        &[
            ("d/a.txt", b"1"),
            ("d/A.TXT", b"22"),
            ("D/a.txt", b"333"),
            ("d/b", b"file"),
            ("d/b/c", b"below"),
        ],
    );
    let t = read(&arch);
    assert_eq!(names(&t, ""), ["d/"]);
    assert_eq!(
        names(&t, "d"),
        [
            "d/A (2).TXT 2",
            "d/a (3).txt 3",
            "d/a.txt 1",
            "d/b (2)/",
            "d/b 4"
        ]
    );
    assert_eq!(names(&t, "d/b (2)"), ["d/b (2)/c 5"]);
    let get = |inner: &str| read_member(&arch, inner, 99, None, &|| false).unwrap();
    assert_eq!(get("d/a (3).txt"), b"333");
    assert_eq!(get("d/b (2)/c"), b"below");
    let _ = fs::remove_dir_all(&out);
}

#[test]
fn a_cancel_stops_the_table() {
    let out = tmp("table-cancel");
    for name in SEVERAL {
        let arch = archive(&out.join(name), &TREE);
        let e = Table::read(&arch, None, &|| true).err();
        assert_eq!(e, Some(ArchiveError::Cancelled), "{name}");
    }
    let _ = fs::remove_dir_all(&out);
}

/// A header that says its name is a gigabyte long is refused, not read into memory.
#[test]
fn an_endless_name_is_refused() {
    let out = tmp("long-name");
    for kind in [
        tar::EntryType::GNULongName,
        tar::EntryType::GNULongLink,
        tar::EntryType::XHeader,
    ] {
        let mut enc = zstd::Encoder::new(File::create(out.join("x.tar.zst")).unwrap(), 1).unwrap();
        enc.write_all(tar_header("././@LongLink", kind, 1 << 30).as_bytes())
            .unwrap();
        for _ in 0..32 {
            enc.write_all(&vec![b'a'; 1 << 20]).unwrap();
        }
        enc.finish().unwrap();
        let e = Table::read(&out.join("x.tar.zst"), None, &|| false).err();
        assert_eq!(e, Some(ArchiveError::TooBig), "{kind:?}");
    }
    let _ = fs::remove_dir_all(&out);
}

#[test]
fn enter_opens_archives_not_documents() {
    for name in [
        "a.zip",
        "A.ZIP",
        "a.7z",
        "a.rar",
        "a.part2.rar",
        "a.r00",
        "a.tar",
        "a.tar.gz",
        "a.tgz",
        "a.tar (1).gz",
        "a.gz",
        "a.xz",
        "a.zst",
        "a.bz2",
        "a.iso",
        "a.7z.001",
        "a.001",
    ] {
        assert!(opens_on_enter(name), "{name}");
    }
    for name in [
        "a.docx", "a.xlsx", "a.jar", "a.apk", "a.epub", "a.cbz", "a.cbr", "a.cb7", "a.cbt",
        "a.nupkg", "a.vsix", "a.txt", "zip", "a.7z.002", "",
    ] {
        assert!(!opens_on_enter(name), "{name}");
    }
}

/// What Ctrl PgDn enters: any archive, by its content; its table can be read too.
#[test]
fn an_archive_is_known_by_its_content() {
    let out = tmp("sniff");
    for name in SEVERAL.iter().chain(&ONE) {
        let arch = archive(&out.join(name), &TREE);
        let hidden = out.join(format!("{name}.docx"));
        fs::rename(&arch, &hidden).unwrap();
        assert!(sniff(&hidden), "{name}");
        assert!(read(&hidden).counts().1 >= 1, "{name}");
    }
    for (name, bytes) in [
        ("a.txt", &b"plain text"[..]),
        ("empty", b""),
        ("a.zip", b"no archive at all"),
        ("short", b"PK"),
    ] {
        fs::write(out.join(name), bytes).unwrap();
        assert!(!sniff(&out.join(name)), "{name}");
    }
    assert!(!sniff(&out) && !sniff(&out.join("non")));
    // a zip that calls itself a rar
    fs::write(out.join("b.rar"), zip(&TREE, None)).unwrap();
    assert_eq!(read(&out.join("b.rar")).kind, "zip");
    let _ = fs::remove_dir_all(&out);
}

/// In a solid RAR nothing after a damaged file can be read: each is named, and the test ends.
#[test]
fn a_damaged_solid_rar_names_what_is_lost() {
    let out = tmp("solid-rar");
    let vols = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/volumes");
    for f in ["vol-solid.rar", "vol-solid.r00", "vol-solid.r01"] {
        fs::copy(vols.join(f), out.join(f)).unwrap();
    }
    let mut bytes = fs::read(out.join("vol-solid.r00")).unwrap();
    let half = bytes.len() / 2;
    bytes[half] ^= 0x55;
    fs::write(out.join("vol-solid.r00"), bytes).unwrap();
    let c = check(&out.join("vol-solid.rar"), None, &Quiet).unwrap();
    assert_eq!(c.files, 3);
    let table = read(&out.join("vol-solid.rar"));
    let order: Vec<_> = table.children("").unwrap().into_iter().collect();
    let first = order
        .iter()
        .position(|e| e.path == c.damaged[0].name)
        .unwrap();
    assert_eq!(c.damaged.len(), 3 - first, "{:?}", c.damaged);
    let _ = fs::remove_dir_all(&out);
}

/// The entries of a zip written by hand, which are its central directory and what is before it.
fn by_hand(n: usize) -> (Vec<u8>, Vec<u8>) {
    let (mut data, mut directory) = (Vec::new(), Vec::new());
    for i in 0..n {
        let (at, name) = (data.len() as u32, format!("f{i}"));
        let size = [1u32.to_le_bytes(), 1u32.to_le_bytes()].concat();
        let crc = crc32fast::hash(b"x").to_le_bytes();
        let lens = [(name.len() as u16).to_le_bytes(), [0; 2]].concat();
        let about = [&[20, 0, 0, 0, 0, 0, 0, 0, 0x21, 0][..], &crc, &size, &lens].concat();
        data.extend([b"PK\x03\x04", &about[..], name.as_bytes(), b"x"].concat());
        let rest = [&[0; 10][..], &at.to_le_bytes(), name.as_bytes()].concat();
        directory.extend([b"PK\x01\x02\x14\0", &about[..], &rest].concat());
    }
    (data, directory)
}

/// The end record of a directory of `size` bytes at `at`.
fn end_of(entries: u16, size: usize, at: usize, comment: &[u8]) -> Vec<u8> {
    let n = entries.to_le_bytes();
    let (size, at) = ((size as u32).to_le_bytes(), (at as u32).to_le_bytes());
    let len = (comment.len() as u16).to_le_bytes();
    [b"PK\x05\x06\0\0\0\0", &n[..], &n, &size, &at, &len, comment].concat()
}

/// The reader stops at the first entry it does not know: the files after it were missing from the
/// table, from what was extracted and from the test, without a word.
#[test]
fn a_zip_whose_directory_is_damaged_is_not_read_in_part() {
    let out = tmp("zip-directory");
    let arch = out.join("x.zip");
    let (data, directory) = by_hand(6);
    let end = end_of(6, directory.len(), data.len(), b"");
    let entry = directory.len() / 6;
    for (what, at) in [("first", 0), ("second", entry), ("last", 5 * entry)] {
        let mut directory = directory.clone();
        directory[at] ^= 1;
        fs::write(&arch, [&data, &directory, &end].map(|b| &b[..]).concat()).unwrap();
        let damaged = Err(ArchiveError::Damaged(None));
        assert_eq!(
            Table::read(&arch, None, &|| false).map(|_| ()),
            damaged,
            "{what}"
        );
        assert!(matches!(
            check(&arch, None, &Quiet),
            Err(ArchiveError::Damaged(_))
        ));
        assert!(extract(&arch, &out.join("back"), &mut |_| {}, &|| false).is_err());
    }
    // a zip in it, stored: it is not the one that is read, whatever of the outer one is damaged
    let inner = zip(&[("inner.txt", b"x")], None);
    let whole = zip(&[("a.txt", b"x"), ("in.zip", &inner)], None);
    let last = |mark: &[u8]| whole.windows(4).rposition(|w| w == mark).unwrap();
    let (entry, end) = (last(b"PK\x01\x02"), last(b"PK\x05\x06"));
    for at in [entry, end, end + 10, end + 15, end + 19] {
        let mut bytes = whole.clone();
        bytes[at] ^= 0x41;
        fs::write(&arch, bytes).unwrap();
        if let Ok(t) = Table::read(&arch, None, &|| false) {
            assert_eq!(names(&t, "").len(), 2, "{at} of {end}");
            assert!(t.is_file("in.zip"));
        }
    }
    let _ = fs::remove_dir_all(&out);
}

/// What honest programs write at the end of a zip.
#[test]
fn a_zip_with_an_odd_end_opens_all_the_same() {
    let out = tmp("zip-ends");
    let arch = out.join("x.zip");
    let good = |bytes: Vec<u8>, files: u64, what: &str| {
        fs::write(&arch, bytes).unwrap();
        assert_eq!(read(&arch).counts(), (0, files), "{what}");
        let checked = check(&arch, None, &Quiet).unwrap();
        assert_eq!((checked.files, checked.damaged), (files, vec![]), "{what}");
    };
    let (data, directory) = by_hand(6);
    let (size, at) = (directory.len(), data.len());
    let zip = |end: Vec<u8>| [&data[..], &directory, &end].concat();
    good(zip(end_of(6, size, at, b"")), 6, "plain");
    good(
        zip(end_of(6, size, at, b"a comment PK\x05\x06 of it")),
        6,
        "comment",
    );
    good(
        [zip(end_of(6, size, at, b"")), vec![0; 300]].concat(),
        6,
        "zeros after",
    );
    let program = noise(5, 7000);
    let before = [&program[..], &zip(end_of(6, size, at, b""))].concat();
    good(before, 6, "a program before, places not moved");
    // (places counted from the start of the program, as `zip -A` makes them)
    let mut moved = directory.clone();
    for entry in moved.chunks_mut(size / 6) {
        let place = u32::from_le_bytes(entry[42..46].try_into().unwrap()) + 7000;
        entry[42..46].copy_from_slice(&place.to_le_bytes());
    }
    let end = end_of(6, size, at + 7000, b"");
    good(
        [&program[..], &data, &moved, &end].concat(),
        6,
        "places moved",
    );
    good(end_of(0, 0, 0, b""), 0, "empty");
    // 65,535 is also how a 64-bit record is announced; and past it, a number cut to 16 bits
    for n in [65_534, 65_535, 65_536 + 3] {
        let (data, directory) = by_hand(n);
        let end = end_of(n as u16, directory.len(), data.len(), b"");
        good(
            [data, directory, end].concat(),
            n as u64,
            &format!("{n} files"),
        );
    }
    // sizes after the data, as a program that cannot go back writes them
    let mut stream = zip::ZipWriter::new_stream(Vec::new());
    for i in 0..3 {
        let options = zip::write::SimpleFileOptions::default();
        stream.start_file(format!("s{i}"), options).unwrap();
        stream.write_all(b"streamed").unwrap();
    }
    good(stream.finish().unwrap().into_inner(), 3, "streamed");
    let _ = fs::remove_dir_all(&out);
}

/// The files `arch` gives once extracted, by their names, sorted; `None` when it is refused.
fn gives(arch: &Path, to: &Path) -> Option<Vec<(String, Vec<u8>)>> {
    let done = extract(arch, to, &mut |_| {}, &|| false);
    let table = Table::read(arch, None, &|| false);
    let mut files = Vec::new();
    if let (Ok(done), Ok(table)) = (&done, &table) {
        assert!(done.failed.is_empty());
        let mut left = vec![String::new()];
        while let Some(folder) = left.pop() {
            for e in table.children(&folder).unwrap() {
                match e.is_dir {
                    true => left.push(e.path),
                    false => files.push((e.path.clone(), fs::read(to.join(&e.path)).unwrap())),
                }
            }
        }
    }
    files.sort();
    let _ = fs::remove_dir_all(to);
    done.ok().map(|_| files)
}

/// A download that stopped: wherever it did, an archive said good has all its files.
#[test]
fn a_cut_archive_is_never_said_good() {
    let out = tmp("cut");
    let (one, two) = (noise(1, 3000), noise(2, 700));
    let items: [Item; 3] = [("d/un", &one), ("d/deux", &two), ("trois", b"3")];
    for name in SEVERAL {
        let arch = archive(&out.join(name), &items);
        let bytes = fs::read(&arch).unwrap();
        let want = gives(&arch, &out.join("back")).unwrap();
        assert!(
            check(&arch, None, &Quiet).unwrap().damaged.is_empty(),
            "{name}"
        );
        // (between two blocks of a tar or an iso, and around each byte of the others' ends)
        let step = if bytes.len() > 100_000 { 2048 } else { 64 };
        let step = if cfg!(windows) { step * 4 } else { step };
        let near = bytes.len().saturating_sub(80)..bytes.len();
        for len in (1..bytes.len()).step_by(step).map(|n| n - 1).chain(near) {
            fs::write(&arch, &bytes[..len]).unwrap();
            let good = check(&arch, None, &Quiet).is_ok_and(|c| c.damaged.is_empty());
            if good {
                let got = gives(&arch, &out.join("back"));
                assert!(
                    got.as_ref() == Some(&want),
                    "{name} cut at {len} of {}",
                    bytes.len()
                );
            }
        }
    }
    let _ = fs::remove_dir_all(&out);
}

/// A tar's reader stops at a block of zeros: what is after it was not read, and not said.
#[test]
fn files_after_the_end_of_a_tar_are_said() {
    let out = tmp("tar-after");
    let arch = out.join("x.tar");
    let mut bytes = tar(&[("a", b"a"), ("b", b"b"), ("c", b"c")]);
    let good = |bytes: &[u8]| {
        fs::write(&arch, bytes).unwrap();
        let c = check(&arch, None, &Quiet).unwrap();
        c.damaged.is_empty()
    };
    assert!(good(&bytes));
    // (one block of zeros is an end too, and so is what GNU tar fills its last record with)
    assert!(good(&bytes[..bytes.len() - 512]));
    assert!(good(&[&bytes[..], &[0; 9000]].concat()));
    bytes[1024..1536].fill(0);
    assert!(!good(&bytes));
    let _ = fs::remove_dir_all(&out);
}

/// What a test can say of a format: its files have a checksum, or only a length.
#[test]
fn a_test_says_whether_the_contents_were_verified() {
    let out = tmp("verified");
    let without = |data: &[u8]| zstd::encode_all(data, 1).unwrap();
    let verified = |arch: &Path| check(arch, None, &Quiet).unwrap().verified;
    for name in SEVERAL {
        let arch = archive(&out.join(name), &[("d/a.txt", b"bonjour")]);
        let want = !matches!(name, "x.tar" | "x.iso");
        assert_eq!(verified(&arch), want, "{name}");
    }
    for name in ONE {
        assert!(
            verified(&archive(&out.join(name), &[("a.txt", b"bonjour")])),
            "{name}"
        );
    }
    let plain = tar(&[("a.txt", &noise(4, 300_000))]);
    let with = {
        let mut e = zstd::Encoder::new(Vec::new(), 1).unwrap();
        e.include_checksum(true).unwrap();
        e.write_all(&plain).unwrap();
        e.finish().unwrap()
    };
    let skipped = [&[0x50, 0x2a, 0x4d, 0x18, 3, 0, 0, 0][..], b"abc"].concat();
    for (bytes, want) in [
        (without(&plain), false),
        (with.clone(), true),
        ([&with[..], &skipped].concat(), true),
    ] {
        fs::write(out.join("y.tar.zst"), bytes).unwrap();
        assert_eq!(verified(&out.join("y.tar.zst")), want);
    }
    // (two in one: both are to have it)
    for (second, want) in [(without(b"b"), false), (zst(b"b"), true)] {
        fs::write(out.join("y.txt.zst"), [zst(b"a"), second].concat()).unwrap();
        assert_eq!(verified(&out.join("y.txt.zst")), want);
    }
    let _ = fs::remove_dir_all(&out);
}

/// Two tars joined, then compressed; or compressed, then joined. The second is not read.
#[test]
fn files_after_the_end_of_a_compressed_tar_are_said() {
    let out = tmp("tar-joined");
    let one = tar(&[("a", b"a")]);
    let two = tar(&[("b", b"b")]);
    let both = [&one[..], &two].concat();
    for (name, pack) in [("x.tar.gz", gz as fn(&[u8]) -> Vec<u8>), ("x.tar.zst", zst)] {
        let arch = out.join(name);
        let zeros = [&one[..], &[0; 9000]].concat();
        for (bytes, good) in [
            (pack(&one), true),
            (pack(&zeros), true),
            (pack(&both), false),
            ([pack(&one), pack(&two)].concat(), false),
        ] {
            fs::write(&arch, bytes).unwrap();
            let c = check(&arch, None, &Quiet).unwrap();
            assert_eq!((c.files, c.damaged.is_empty()), (1, good), "{name}");
            if !good {
                let said = "Des fichiers suivent la fin de cette archive : ils n'ont pas été lus.";
                assert_eq!(c.damaged[0].message, said);
            }
        }
    }
    let _ = fs::remove_dir_all(&out);
}

/// The end of a rar 4, and that of a rar 5 whose names are encrypted, is not known.
#[test]
fn a_test_says_whether_files_may_be_missing() {
    let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data");
    for (name, password, complete) in [
        ("rar4-enc.rar", "parola ✓ 123", false),
        ("generated/enc-solid-headers.rar", "şifre 123", false),
        ("volumes/vol-enc.part1.rar", "parça şifresi", false),
        ("generated/enc-files.rar", "şifre 123", true),
        ("volumes/vol.part1.rar", "", true),
        ("volumes/vol-solid.rar", "", true),
    ] {
        let password = (!password.is_empty()).then(|| pw(password));
        let c = check(&data.join(name), password.as_ref(), &Quiet).unwrap();
        assert_eq!((c.damaged, c.complete), (vec![], complete), "{name}");
    }
}
