use std::cell::Cell;
use std::io::{self, Cursor, Read, Seek, SeekFrom};
use std::rc::Rc;

use hadris_fs::{Content, Node as TreeNode, Tree};

use super::*;

/// An image on a drive that can be unplugged.
struct Drive {
    image: Cursor<Vec<u8>>,
    gone: Rc<Cell<bool>>,
}

/// "The device is not ready", "Input/output error".
fn unplugged() -> io::Error {
    io::Error::from_raw_os_error(if cfg!(windows) { 21 } else { 5 })
}

impl Read for Drive {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.gone.get() {
            return Err(unplugged());
        }
        self.image.read(buf)
    }
}

impl Seek for Drive {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.image.seek(to)
    }
}

/// A drive unplugged while a member is read: the system's own words, not a damaged archive.
#[test]
fn a_drive_that_goes_away_is_not_a_damaged_image() {
    let dir = std::env::temp_dir().join(format!("hold-iso-gone-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("a.iso");
    let mut tree = Tree::new();
    let content = Content::bytes(vec![7u8; 200_000]);
    tree.insert("BIG.BIN", TreeNode::file(content)).unwrap();
    let file = std::fs::File::options()
        .read(true)
        .write(true)
        .create_new(true)
        .open(&path)
        .unwrap();
    let to = hadris_storage::host::FileDevice::new(file).unwrap();
    hadris_iso::sync::write(to, &tree, &hadris_iso::IsoOptions::default()).unwrap();
    let image = Cursor::new(std::fs::read(&path).unwrap());
    std::fs::remove_dir_all(&dir).unwrap();

    let gone = Rc::new(Cell::new(false));
    let drive: Box<dyn ReadSeek> = Box::new(Drive {
        image,
        gone: gone.clone(),
    });
    let blocks = BlockSize::new(2048).unwrap();
    let Ok(device) = StreamDevice::new(ReadOnly::new(StdIo::new(drive)), blocks) else {
        panic!("the image opens")
    };
    let Ok(mut fs) = IsoFs::mount(device, MountOptions::new()) else {
        panic!("the image mounts")
    };
    let big = walk(&mut fs, &|| Ok(())).unwrap().remove(0);
    fs.open(big.id, OpenMode::Read).unwrap();
    let mut reader = NodeReader {
        fs: &mut fs,
        node: big.id,
        off: 0,
        size: big.size,
    };
    reader.read_exact(&mut [0; 4096]).unwrap();
    gone.set(true);
    let e = io::copy(&mut reader, &mut io::sink()).unwrap_err();
    assert_eq!(
        ArchiveError::from(e),
        ArchiveError::Io(crate::messages::os_text(&unplugged()))
    );
}
