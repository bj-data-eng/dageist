use std::fs::OpenOptions;
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Component, Path, Prefix};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use windows_namespace_request_sys::{
    FileType, QueryFileBasicInfo, QueryFileIdInfo, QueryFileType, QueryVolumeInformation,
};

use super::Stat;

const FILE_READ_ATTRIBUTES: u32 = 0x80;
const FILE_SHARE_READ: u32 = 0x1;
const FILE_SHARE_DELETE: u32 = 0x4;
const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x10;
const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
const NTFS: [u16; 4] = [b'N' as u16, b'T' as u16, b'F' as u16, b'S' as u16];
const WINDOWS_EPOCH_OFFSET: Duration = Duration::from_secs(11_644_473_600);
const CHANGE_TIME_SETTLE: Duration = Duration::from_millis(32);

pub(super) fn is_canonical(path: &Path) -> Option<()> {
    let Component::Prefix(prefix) = path.components().next()? else {
        return None;
    };
    let string = path.to_str()?;
    let ordinary = string.strip_prefix(r"\\?\").unwrap_or(string);
    if !path.is_absolute()
        || ordinary.contains(['*', '?', '[', ']', '{', '}'])
        || path.components().any(|component| {
            matches!(component, Component::Normal(name) if name.to_str().is_some_and(|name| name.contains(':')))
        })
    {
        return None;
    }

    // Only local drive paths use this machine's clock. Polars strips the verbatim prefix
    // and changes backslashes to forward slashes, so check that its spelling still refers
    // to the same path.
    match prefix.kind() {
        Prefix::Disk(_) => {
            let canonical = path.canonicalize().ok()?;
            (canonical.to_str()?.strip_prefix(r"\\?\")? == string).then_some(())
        }
        Prefix::VerbatimDisk(_) => {
            let scan_path = ordinary.replace('\\', "/");
            let canonical = Path::new(&scan_path).canonicalize().ok()?;
            (canonical.as_os_str() == path.as_os_str()).then_some(())
        }
        _ => None,
    }
}

pub(super) fn file_stamp(path: &Path) -> Option<Stat> {
    stable_stamp(path, false)
}

pub(super) fn parent_stamp(path: &Path, check_change_time: bool) -> Option<Stat> {
    if check_change_time {
        stable_stamp(path, true)
    } else {
        read_stamp(path, true)
    }
}

fn stable_stamp(path: &Path, directory: bool) -> Option<Stat> {
    let start = SystemTime::now();
    let initial = read_stamp(path, directory)?;
    let wait = until_stable(initial.changed, start)?;
    if wait.is_zero() {
        return Some(initial);
    }

    // NTFS can give consecutive changes the same timestamp in a system clock tick. An
    // observation is usable once the recorded change predates two ordinary clock ticks.
    // Reopen after waiting so the observation describes the file beyond that window.
    std::thread::sleep(wait);
    let start = SystemTime::now();
    let latest = read_stamp(path, directory)?;
    until_stable(latest.changed, start)?
        .is_zero()
        .then_some(latest)
}

fn read_stamp(path: &Path, directory: bool) -> Option<Stat> {
    // Directory handles require backup semantics. Inspect reparse points themselves so an
    // alias introduced after canonicalization cannot be mistaken for its target.
    let mut options = OpenOptions::new();
    options.custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT);
    if directory {
        options.access_mode(FILE_READ_ATTRIBUTES);
    } else {
        // Windows filesystems can defer timestamps while a writer is open. Ask for read
        // sharing without write sharing only for this observation. An existing writer
        // makes the source ineligible for caching until the writer closes.
        options
            .read(true)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_DELETE);
    }
    let file = options.open(path).ok()?;
    let size = if directory {
        0
    } else {
        file.metadata().ok()?.len()
    };
    let basic = QueryFileBasicInfo::new(file);
    let info = basic.perform().ok()?;
    let attributes = info.file_attributes();
    if (attributes & FILE_ATTRIBUTE_DIRECTORY != 0) != directory
        || attributes & FILE_ATTRIBUTE_REPARSE_POINT != 0
        || info.change_time() <= 0
        || (!directory && info.last_write_time() <= 0)
        || QueryFileType::new(basic.handle().clone()).perform().ok()? != FileType::DISK
    {
        return None;
    }
    let id = QueryFileIdInfo::new(basic.handle().clone())
        .perform()
        .ok()?;
    if !directory {
        let volume = QueryVolumeInformation::new(basic.handle().clone())
            .perform()
            .ok()?;
        if volume.filesystem_name().as_units() != NTFS {
            return None;
        }
    }
    let inode = u128::from_le_bytes(id.file_id());
    if inode == 0 || id.volume_serial_number() == 0 {
        return None;
    }
    Some(Stat {
        device: id.volume_serial_number(),
        inode,
        size,
        modified: split_file_time(info.last_write_time()),
        changed: split_file_time(info.change_time()),
    })
}

fn until_stable(changed: (i64, i64), start: SystemTime) -> Option<Duration> {
    let start = start.duration_since(UNIX_EPOCH).ok()? + WINDOWS_EPOCH_OFFSET;
    let changed = Duration::new(
        u64::try_from(changed.0).ok()?,
        u32::try_from(changed.1).ok()?,
    );
    let age = start.checked_sub(changed)?;
    Some(CHANGE_TIME_SETTLE.saturating_sub(age))
}

fn split_file_time(ticks: i64) -> (i64, i64) {
    const TICKS_PER_SECOND: i64 = 10_000_000;
    (ticks / TICKS_PER_SECOND, ticks % TICKS_PER_SECOND * 100)
}
