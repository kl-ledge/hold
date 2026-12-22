// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-win/src/drives.rs at 00303a5, adapted for Hold.

//! The disk under a path, for the copy engine and the queue: whether the path is on the
//! network, what kind of disk holds it (how many files the engine copies at once), and the
//! number of the physical disk (two operations on one disk never run together).
//!
//! Each answer is a property query on the volume, opened with no access rights: no
//! administrator rights, nothing read from the disk's files. Still for a worker thread: a
//! sleeping disk may take a moment to answer.

use std::path::Path;

use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::Ioctl::{
    DEVICE_SEEK_PENALTY_DESCRIPTOR, IOCTL_STORAGE_GET_DEVICE_NUMBER, IOCTL_STORAGE_QUERY_PROPERTY,
    PropertyStandardQuery, STORAGE_DEVICE_NUMBER, STORAGE_PROPERTY_QUERY,
    StorageDeviceSeekPenaltyProperty,
};
use windows::core::PCWSTR;

use hold_core::drive::DriveKind;

use crate::drives::kind_of;
use crate::trace::trace;
use crate::wide::wide;

/// The kind of disk a path is on, as the copy engine sizes its work for it: how many files
/// it copies at once.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiskKind {
    /// A spinning disk (also in a USB enclosure that does not say what it holds): one file
    /// at a time.
    Hdd,
    /// An SSD on SATA (or another bus that says it has no seek penalty).
    SataSsd,
    /// An NVMe SSD with DRAM of its own.
    NvmeSsd,
    /// An NVMe SSD that borrows the PC's memory (Host Memory Buffer) instead of having DRAM.
    DramlessSsd,
    /// Removable media: a USB stick, a memory card.
    UsbStick,
    /// A network share or a mapped network drive.
    Network,
    /// Windows did not say.
    Unknown,
}

/// How a disk is attached, as Windows' storage stack reports it (`STORAGE_BUS_TYPE`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bus {
    /// NVMe.
    Nvme,
    /// SATA or ATA.
    Sata,
    /// USB.
    Usb,
    /// SD or MMC.
    Sd,
    /// A RAID controller.
    Raid,
    /// Storage Spaces.
    Spaces,
    /// SCSI or SAS.
    Scsi,
    /// A virtual disk (VHD, a virtual machine's).
    Virtual,
    /// Another bus, by Windows' number.
    Other(u32),
}

impl Bus {
    fn from_raw(v: u32) -> Bus {
        match v {
            17 => Bus::Nvme,
            11 | 3 => Bus::Sata,
            7 => Bus::Usb,
            12 | 13 => Bus::Sd,
            8 => Bus::Raid,
            16 => Bus::Spaces,
            1 | 10 => Bus::Scsi,
            14 | 15 => Bus::Virtual,
            v => Bus::Other(v),
        }
    }
}

/// What the copy engine wants to know about the disk under a drive letter. Every part is
/// `None` when Windows did not say.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DiskInfo {
    /// How it is attached.
    pub bus: Option<Bus>,
    /// Whether it has a seek penalty (a spinning disk).
    pub seek_penalty: Option<bool>,
    /// A USB stick or a memory card.
    pub removable: bool,
    /// An NVMe drive's Host Memory Buffer wish, in KiB (preferred, minimum): a drive that
    /// asks for one has (almost always) no DRAM of its own. `Some((0, 0))`: an NVMe drive
    /// that asks for none.
    pub host_memory_buffer_kib: Option<(u32, u32)>,
}

impl DiskInfo {
    /// A DRAM-less SSD: an NVMe drive that asks the PC for a host memory buffer.
    pub fn dramless(&self) -> Option<bool> {
        self.host_memory_buffer_kib
            .map(|(preferred, min)| preferred > 0 || min > 0)
    }
}

/// Whether `p` is on the network: a `\\server\share` path or a mapped network drive. One
/// system call; nothing is read from the share.
pub fn is_network_path(p: &Path) -> bool {
    let s = p.to_string_lossy();
    let s = match s.strip_prefix(r"\\?\UNC\") {
        Some(rest) => format!(r"\\{rest}"),
        None => s.strip_prefix(r"\\?\").unwrap_or(&s).to_string(),
    };
    if s.starts_with(r"\\") {
        return true;
    }
    let mut c = s.chars();
    matches!((c.next(), c.next()), (Some(l), Some(':')) if l.is_ascii_alphabetic() && kind_of(l) == DriveKind::Network)
}

/// What kind of disk `path` is on, from what Windows reports (no administrator rights).
pub fn disk_kind(path: &Path) -> DiskKind {
    if is_network_path(path) {
        return DiskKind::Network;
    }
    kind_from(&disk_info(path))
}

/// The kind a [`DiskInfo`] stands for. A USB enclosure seldom passes a disk's seek penalty
/// on: unknown there means a spinning disk.
pub fn kind_from(i: &DiskInfo) -> DiskKind {
    match (i.seek_penalty, i.bus, i.removable) {
        (Some(true), _, _) => DiskKind::Hdd,
        (_, _, true) => DiskKind::UsbStick,
        (None, Some(Bus::Usb), _) => DiskKind::Hdd,
        (_, Some(Bus::Nvme), _) if i.dramless() == Some(true) => DiskKind::DramlessSsd,
        (_, Some(Bus::Nvme), _) => DiskKind::NvmeSsd,
        (Some(false), _, _) => DiskKind::SataSsd,
        _ => DiskKind::Unknown,
    }
}

/// The number Windows gives the physical disk that holds `path` (`\\.\PhysicalDriveN`).
/// Two folders of one volume, and two volumes of one disk, give the same number. `None` on
/// the network, for a volume over several disks, or when Windows does not say.
pub fn disk_number(path: &Path) -> Option<u32> {
    if is_network_path(path) {
        return None;
    }
    let h = open_volume(path)?;
    let mut n = STORAGE_DEVICE_NUMBER::default();
    let mut got = 0u32;
    // SAFETY: `h` is an open volume handle; the out buffer is a live STORAGE_DEVICE_NUMBER
    // and its size is given; no input buffer.
    // https://learn.microsoft.com/windows/win32/api/winioctl/ni-winioctl-ioctl_storage_get_device_number
    let r = unsafe {
        DeviceIoControl(
            h.0,
            IOCTL_STORAGE_GET_DEVICE_NUMBER,
            None,
            0,
            Some(std::ptr::from_mut(&mut n).cast()),
            size_of::<STORAGE_DEVICE_NUMBER>() as u32,
            Some(&mut got),
            None,
        )
    };
    r.map_err(|e| trace!("disk number of {}: {e}", path.display()))
        .ok()?;
    Some(n.DeviceNumber)
}

/// A volume handle, closed when dropped.
struct Volume(HANDLE);

impl Drop for Volume {
    fn drop(&mut self) {
        // SAFETY: the handle was opened by `open_volume` and is closed once.
        // https://learn.microsoft.com/windows/win32/api/handleapi/nf-handleapi-closehandle
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// The volume of drive letter `path` (`\\.\C:`), opened with no access rights: a property
/// query needs none. `None` for a path without a drive letter.
fn open_volume(path: &Path) -> Option<Volume> {
    let s = path.to_str()?;
    let b = s.strip_prefix(r"\\?\").unwrap_or(s).as_bytes();
    if b.len() < 2 || b[1] != b':' || !b[0].is_ascii_alphabetic() {
        return None;
    }
    let dev = wide(format!(r"\\.\{}:", b[0] as char));
    // SAFETY: `dev` is NUL-terminated UTF-16 that outlives the call; no security
    // attributes, no template.
    // https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-createfilew
    let h = unsafe {
        CreateFileW(
            PCWSTR(dev.as_ptr()),
            0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_FLAGS_AND_ATTRIBUTES(0),
            None,
        )
    }
    .map_err(|e| trace!("open volume of {}: {e}", path.display()))
    .ok()?;
    Some(Volume(h))
}

/// One `IOCTL_STORAGE_QUERY_PROPERTY` on the volume of `path`: `input` in, the bytes
/// Windows wrote out.
fn storage_query(path: &Path, input: &[u8], out_len: usize) -> Option<Vec<u8>> {
    let h = open_volume(path)?;
    let mut out = vec![0u8; out_len.max(input.len())];
    let mut got = 0u32;
    // SAFETY: `h` is an open volume handle; `input` and `out` are live buffers whose sizes
    // are given.
    // https://learn.microsoft.com/windows/win32/api/winioctl/ni-winioctl-ioctl_storage_query_property
    let r = unsafe {
        DeviceIoControl(
            h.0,
            IOCTL_STORAGE_QUERY_PROPERTY,
            Some(input.as_ptr().cast()),
            input.len() as u32,
            Some(out.as_mut_ptr().cast()),
            out.len() as u32,
            Some(&mut got),
            None,
        )
    };
    r.map_err(|e| trace!("storage query of {}: {e}", path.display()))
        .ok()?;
    out.truncate(got as usize);
    Some(out)
}

/// Whether the disk holding `path` has a seek penalty (a spinning disk): `None` when it
/// cannot be told (network paths, no access).
fn seek_penalty(path: &Path) -> Option<bool> {
    let q = STORAGE_PROPERTY_QUERY {
        PropertyId: StorageDeviceSeekPenaltyProperty,
        QueryType: PropertyStandardQuery,
        AdditionalParameters: [0],
    };
    // SAFETY: STORAGE_PROPERTY_QUERY is plain data; the slice covers exactly its bytes and
    // lives as long as `q`.
    let input = unsafe {
        std::slice::from_raw_parts(
            std::ptr::from_ref(&q).cast::<u8>(),
            size_of::<STORAGE_PROPERTY_QUERY>(),
        )
    };
    let out = storage_query(path, input, size_of::<DEVICE_SEEK_PENALTY_DESCRIPTOR>())?;
    // DEVICE_SEEK_PENALTY_DESCRIPTOR: Version, Size, then the BOOLEAN
    out.get(8).map(|&b| b != 0)
}

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    b.get(at..at + 4)
        .map(|x| u32::from_le_bytes([x[0], x[1], x[2], x[3]]))
}

/// Whether the drive of `path` is removable (USB stick, SD card).
fn is_removable(path: &Path) -> bool {
    let s = path.to_string_lossy();
    let s = s.strip_prefix(r"\\?\").unwrap_or(&s);
    let mut c = s.chars();
    matches!((c.next(), c.next()), (Some(l), Some(':')) if l.is_ascii_alphabetic() && kind_of(l) == DriveKind::Removable)
}

/// The disk under drive letter `path`: its bus, seek penalty and (NVMe) host memory
/// buffer. No administrator rights.
pub fn disk_info(path: &Path) -> DiskInfo {
    let mut info = DiskInfo {
        seek_penalty: seek_penalty(path),
        removable: is_removable(path),
        ..Default::default()
    };
    // StorageDeviceProperty (0), standard query: STORAGE_DEVICE_DESCRIPTOR
    let q = [0u32.to_le_bytes(), 0u32.to_le_bytes(), [0; 4]].concat();
    if let Some(d) = storage_query(path, &q, 1024) {
        info.bus = u32_at(&d, 28).map(Bus::from_raw);
        info.removable |= d.get(10).is_some_and(|&r| r != 0);
    }
    if info.bus == Some(Bus::Nvme) {
        info.host_memory_buffer_kib = nvme_host_memory_buffer(path);
    }
    info
}

/// An NVMe drive's Identify Controller data, HMPRE and HMMIN (bytes 272 and 276, in 4 KiB
/// units), through the storage stack's protocol-specific query
/// (`StorageAdapterProtocolSpecificProperty`, `ProtocolTypeNvme`, `NVMeDataTypeIdentify`,
/// CNS 1).
fn nvme_host_memory_buffer(path: &Path) -> Option<(u32, u32)> {
    const IDENTIFY_LEN: u32 = 4096;
    const SPECIFIC_LEN: u32 = 40; // STORAGE_PROTOCOL_SPECIFIC_DATA
    let mut q = Vec::with_capacity((8 + SPECIFIC_LEN + IDENTIFY_LEN) as usize);
    q.extend_from_slice(&49u32.to_le_bytes()); // StorageAdapterProtocolSpecificProperty
    q.extend_from_slice(&0u32.to_le_bytes()); // PropertyStandardQuery
    for v in [3u32, 1, 1, 0, SPECIFIC_LEN, IDENTIFY_LEN, 0, 0, 0, 0] {
        // ProtocolTypeNvme, NVMeDataTypeIdentify, CNS controller, sub value, data offset, data length, …
        q.extend_from_slice(&v.to_le_bytes());
    }
    q.resize((8 + SPECIFIC_LEN + IDENTIFY_LEN) as usize, 0);
    let d = storage_query(path, &q, q.len())?;
    // STORAGE_PROTOCOL_DATA_DESCRIPTOR: Version, Size, then the specific data, whose offset counts from itself (byte 8)
    let data_at = 8 + u32_at(&d, 8 + 16)? as usize;
    let hmpre = u32_at(&d, data_at + 272)?;
    let hmmin = u32_at(&d, data_at + 276)?;
    Some((hmpre * 4, hmmin * 4))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_windows_says_becomes_a_kind() {
        let d = |seek, bus, removable, hmb| DiskInfo {
            seek_penalty: seek,
            bus,
            removable,
            host_memory_buffer_kib: hmb,
        };
        assert_eq!(
            kind_from(&d(Some(true), Some(Bus::Sata), false, None)),
            DiskKind::Hdd
        );
        assert_eq!(
            kind_from(&d(None, Some(Bus::Usb), false, None)),
            DiskKind::Hdd,
            "a USB enclosure that doesn't say"
        );
        assert_eq!(
            kind_from(&d(None, Some(Bus::Usb), true, None)),
            DiskKind::UsbStick
        );
        assert_eq!(
            kind_from(&d(Some(false), Some(Bus::Nvme), false, Some((0, 0)))),
            DiskKind::NvmeSsd
        );
        assert_eq!(
            kind_from(&d(Some(false), Some(Bus::Nvme), false, Some((65536, 3292)))),
            DiskKind::DramlessSsd
        );
        assert_eq!(
            kind_from(&d(Some(false), Some(Bus::Sata), false, None)),
            DiskKind::SataSsd
        );
        assert_eq!(kind_from(&d(None, None, false, None)), DiskKind::Unknown);
    }

    #[test]
    fn shares_are_on_the_network_and_the_system_drive_is_not() {
        assert!(is_network_path(Path::new(r"\\server\share\folder")));
        assert!(is_network_path(Path::new(r"\\?\UNC\server\share")));
        let sys = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
        assert!(!is_network_path(Path::new(&format!(r"{sys}\Windows"))));
        assert!(!is_network_path(Path::new(&format!(r"\\?\{sys}\Windows"))));
        assert!(!is_network_path(Path::new("relative")));
        assert_eq!(disk_kind(Path::new(r"\\server\share")), DiskKind::Network);
    }

    #[test]
    fn disk_number_same_for_two_folders_of_a_volume() {
        let base = std::env::temp_dir().join(format!("hold-disk-{}", std::process::id()));
        let (a, b) = (base.join("a"), base.join("b").join("c"));
        std::fs::create_dir_all(&a).unwrap();
        std::fs::create_dir_all(&b).unwrap();
        let (na, nb) = (disk_number(&a), disk_number(&b));
        let _ = std::fs::remove_dir_all(&base);
        // (a virtual disk, as on CI runners, may not answer: then both say so alike)
        eprintln!("disk number of the temp folder: {na:?}");
        assert_eq!(na, nb);
        let root = a.ancestors().last().unwrap().to_path_buf();
        assert_eq!(
            disk_number(&root),
            na,
            "the drive's root is on the same disk"
        );
        assert_eq!(disk_number(Path::new(r"\\server\share\x")), None);
        assert_eq!(disk_number(Path::new("relative")), None);
    }
}
