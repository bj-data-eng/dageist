//! Deciding whether a source file is still the file that was observed.
//!
//! A source is one regular file named by a canonical absolute path. Its identity is the file's
//! device, inode, size and timestamps together with the device and inode of every directory
//! that resolves the path, so a file or a directory swapped for another cannot be mistaken for
//! the original. Its version adds the change time of each of those directories, which a
//! transient swap moves even when the original returns. An observation stamps each component
//! without listing a directory or reading the file, and does not lock the path
//! against a later change.
//!
//! Unix stamps use the device and inode. Windows stamps use the volume serial number and
//! 128-bit file ID on local NTFS drives. Both require a filesystem that reports change times.

use std::path::Path;

#[cfg(windows)]
mod windows;

/// The identity of a source file and of the directories that resolve its path.
///
/// Two identities are equal when the same file at the same size and times is reached through
/// the same directories. A directory's change time is not part of it, so later changes under a
/// directory, such as a sibling added beside the file, do not disturb it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct SourceIdentity {
    file: Stat,
    parents: Vec<(u64, u128)>,
}

impl SourceIdentity {
    /// The identity of the file at `path`, or `None` when `path` is not a canonical absolute
    /// path to a regular file, names a pattern, or was changed while it was observed.
    pub(crate) fn observe(path: &Path) -> Option<Self> {
        observe_path(path, false).map(|version| version.identity)
    }

    /// The number of directories that resolve the path.
    pub(crate) const fn depth(&self) -> usize {
        self.parents.len()
    }
}

/// An identity with the change time of each directory that resolves the path.
///
/// Versions are strict. A directory swapped for another and put back has the identity it had,
/// not the version, which is what a native read needs to know before it trusts the rows it read.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct SourceVersion {
    identity: SourceIdentity,
    ancestor_changes: Vec<(i64, i64)>,
}

impl SourceVersion {
    /// The version of the file at `path`, under the same conditions as
    /// [`SourceIdentity::observe`].
    pub(crate) fn observe(path: &Path) -> Option<Self> {
        observe_path(path, true)
    }

    pub(crate) const fn identity(&self) -> &SourceIdentity {
        &self.identity
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Stat {
    device: u64,
    inode: u128,
    size: u64,
    modified: (i64, i64),
    changed: (i64, i64),
}

#[cfg(unix)]
fn stamp_path(path: &Path, directory: bool) -> Option<Stat> {
    use std::os::unix::fs::MetadataExt;

    let meta = std::fs::symlink_metadata(path).ok()?;
    let changed = (meta.ctime(), meta.ctime_nsec());
    if meta.ino() == 0
        || changed == (0, 0)
        || (directory && !meta.is_dir())
        || (!directory && (!meta.is_file() || meta.modified().is_err()))
    {
        return None;
    }
    Some(Stat {
        device: meta.dev(),
        inode: u128::from(meta.ino()),
        size: meta.len(),
        modified: (meta.mtime(), meta.mtime_nsec()),
        changed,
    })
}

#[cfg(unix)]
fn is_canonical(path: &Path) -> Option<()> {
    (path.is_absolute()
        && !path.to_str()?.contains(['*', '?', '[', ']', '{', '}'])
        && path.canonicalize().ok()?.as_os_str() == path.as_os_str())
    .then_some(())
}

#[cfg(unix)]
fn file_stamp(path: &Path) -> Option<Stat> {
    stamp_path(path, false)
}

#[cfg(unix)]
fn parent_stamp(path: &Path, _check_change_time: bool) -> Option<Stat> {
    stamp_path(path, true)
}

#[cfg(windows)]
use windows::{file_stamp, is_canonical, parent_stamp};

#[cfg(any(unix, windows))]
fn observe_path(path: &Path, check_ancestor_changes: bool) -> Option<SourceVersion> {
    // A scan pattern or a remote location can refer to inputs other than the file a stamp sees.
    // The scan uses the configured path, and an alias can be retargeted during a read and
    // restored before the next check, so only the canonical component path is observed.
    is_canonical(path)?;
    let initial = file_stamp(path)?;
    let mut parents = Vec::new();
    let mut ancestor_changes = Vec::new();
    for parent in path.ancestors().skip(1) {
        let stamp = parent_stamp(parent, check_ancestor_changes)?;
        parents.push((stamp.device, stamp.inode));
        ancestor_changes.push(stamp.changed);
    }
    // The file is read again after its directories, so a replacement made while they were read
    // is not observed as the original.
    if file_stamp(path)? != initial {
        return None;
    }
    Some(SourceVersion {
        identity: SourceIdentity {
            file: initial,
            parents,
        },
        ancestor_changes,
    })
}

#[cfg(not(any(unix, windows)))]
fn observe_path(_path: &Path, _check_ancestor_changes: bool) -> Option<SourceVersion> {
    None
}

/// The parent folders under `tmp/` in which the core's and the host's tests make the source
/// files they stamp. A stamp records the change time of every directory on a file's path,
/// `tmp/` among them, and making one of these parents changes `tmp/`. Every fixture therefore
/// makes all of them before it stamps anything, so that on a fresh checkout no test makes a
/// parent under a file another test, in this process or the host's, has already stamped. The
/// host's tests keep the same list.
#[cfg(all(test, any(unix, windows)))]
pub(crate) const FIXTURE_PARENTS: [&str; 3] = [
    "tmp/source-stamp-fixtures",
    "tmp/core-working-input-fixtures",
    "tmp/working-input-fixtures",
];

/// Makes every folder in [`FIXTURE_PARENTS`] and returns the checkout's root.
#[cfg(all(test, any(unix, windows)))]
pub(crate) fn make_fixture_parents() -> &'static Path {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    for parent in FIXTURE_PARENTS {
        std::fs::create_dir_all(root.join(parent)).expect("a fixture parent");
    }
    root
}

#[cfg(all(test, any(unix, windows)))]
mod tests {
    use std::fs::{self, FileTimes};
    use std::path::PathBuf;
    use std::sync::{Mutex, MutexGuard, PoisonError};

    use super::*;

    struct Folder {
        path: PathBuf,
        _exclusive: MutexGuard<'static, ()>,
    }

    impl Folder {
        fn new() -> Self {
            static FIXTURES: Mutex<()> = Mutex::new(());
            let exclusive = FIXTURES.lock().unwrap_or_else(PoisonError::into_inner);
            // Under a folder of its own, so that nothing made in the system's temporary
            // folder changes the change time of a directory the stamps read. The guard
            // prevents another source-stamp fixture from changing the shared parent.
            let parent = make_fixture_parents().join("tmp/source-stamp-fixtures");
            let path = parent.join(format!(
                "{}-{:?}",
                std::process::id(),
                std::thread::current().id()
            ));
            fs::create_dir_all(&path).expect("a fixture directory");
            Self {
                path: path
                    .canonicalize()
                    .expect("the canonical fixture directory"),
                _exclusive: exclusive,
            }
        }

        fn file(&self, name: &str, contents: &str) -> PathBuf {
            let path = self.path.join(name);
            fs::write(&path, contents).expect("a fixture file");
            path
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    #[test]
    fn an_atomic_replacement_at_the_same_path_changes_the_identity() {
        let folder = Folder::new();
        let path = folder.file("source.csv", "value\n1\n");
        let before = SourceIdentity::observe(&path).expect("a regular file");
        let modified = fs::metadata(&path).unwrap().modified().unwrap();
        let replacement = folder.file("replacement.csv", "value\n2\n");
        fs::OpenOptions::new()
            .write(true)
            .open(&replacement)
            .expect("open the replacement")
            .set_times(FileTimes::new().set_modified(modified))
            .expect("hold the modification time fixed");
        fs::rename(replacement, &path).expect("replace the source at the same path");
        let after = SourceIdentity::observe(&path).expect("the replacement file");
        // The replacement has the same size and modification time, and only its inode and
        // change time tell it from the original.
        assert_eq!(before.file.size, after.file.size);
        assert_eq!(before.file.modified, after.file.modified);
        assert_ne!(before.file.inode, after.file.inode);
        assert_ne!(before, after);
    }

    #[test]
    fn an_in_place_edit_with_the_same_size_and_modified_time_changes_the_stamp() {
        let folder = Folder::new();
        let path = folder.file("source.csv", "value\n1\n");
        let before = SourceIdentity::observe(&path).expect("the original file");
        let modified = fs::metadata(&path).unwrap().modified().unwrap();
        fs::write(&path, "value\n2\n").unwrap();
        fs::OpenOptions::new()
            .write(true)
            .open(&path)
            .unwrap()
            .set_times(FileTimes::new().set_modified(modified))
            .unwrap();
        let after = SourceIdentity::observe(&path).expect("the edited file");

        assert_eq!(before.file.device, after.file.device);
        assert_eq!(before.file.inode, after.file.inode);
        assert_eq!(before.file.size, after.file.size);
        assert_eq!(before.file.modified, after.file.modified);
        assert_ne!(before.file.changed, after.file.changed);
    }

    #[test]
    fn a_restored_directory_keeps_the_identity_and_changes_the_version() {
        let folder = Folder::new();
        let parent = folder.path.join("parent");
        let replacement = folder.path.join("replacement");
        let held = folder.path.join("held");
        fs::create_dir(&parent).unwrap();
        fs::create_dir(&replacement).unwrap();
        let leaf = parent.join("source.csv");
        fs::write(&leaf, "value\n1\n").unwrap();
        fs::write(replacement.join("source.csv"), "value\n2\n").unwrap();
        let before = SourceVersion::observe(&leaf).expect("the original file");

        fs::rename(&parent, &held).unwrap();
        fs::rename(&replacement, &parent).unwrap();
        let swapped = SourceIdentity::observe(&leaf).expect("the substituted file");
        assert_ne!(*before.identity(), swapped);
        fs::rename(&parent, &replacement).unwrap();
        fs::rename(&held, &parent).unwrap();

        let after = SourceVersion::observe(&leaf).expect("the restored file");
        assert_eq!(before.identity(), after.identity());
        assert_ne!(before.ancestor_changes[0], after.ancestor_changes[0]);
        assert_ne!(before, after);
    }

    #[test]
    fn adding_a_sibling_keeps_the_identity() {
        let folder = Folder::new();
        let path = folder.file("source.csv", "value\n1\n");
        let before = SourceIdentity::observe(&path).expect("a regular file");
        folder.file("unrelated.csv", "unrelated\n");
        assert_eq!(SourceIdentity::observe(&path), Some(before));
    }

    #[test]
    fn only_a_canonical_absolute_path_to_a_regular_file_is_observed() {
        let folder = Folder::new();
        let source = folder.file("source.csv", "value\n1\n");
        let missing = folder.path.join("missing.csv");

        assert!(SourceIdentity::observe(&source).is_some());
        assert!(SourceIdentity::observe(&folder.path).is_none());
        assert!(SourceIdentity::observe(&missing).is_none());
        assert!(SourceIdentity::observe(Path::new("source.csv")).is_none());
        assert!(SourceIdentity::observe(Path::new("")).is_none());
    }

    #[test]
    fn a_file_whose_path_holds_pattern_characters_is_observed() {
        let folder = Folder::new();
        let parent = folder.path.join("p [2024] {1}");
        fs::create_dir(&parent).expect("a fixture folder");
        for name in ["set[1].csv", "brace{1,2}.csv", "any*.csv", "one?.csv"] {
            // Windows permits neither character in a file name.
            if cfg!(windows) && name.contains(['*', '?']) {
                continue;
            }
            let path = parent.join(name);
            fs::write(&path, "value\n1\n").expect("a fixture file");
            assert!(SourceIdentity::observe(&path).is_some(), "{name}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_file_or_directory_symlink_is_not_a_canonical_source() {
        use std::os::unix::fs::symlink;

        let folder = Folder::new();
        let source = folder.file("source.csv", "value\n1\n");
        let alias = folder.path.join("alias.csv");
        symlink(&source, &alias).expect("a file alias");
        let directory_alias = folder.path.join("directory-alias");
        symlink(&folder.path, &directory_alias).expect("a directory alias");

        assert!(SourceIdentity::observe(&source).is_some());
        assert!(SourceIdentity::observe(&alias).is_none());
        assert!(SourceIdentity::observe(&directory_alias.join("source.csv")).is_none());
    }

    #[cfg(windows)]
    #[test]
    fn canonical_drive_and_verbatim_paths_observe_the_same_file() {
        let folder = Folder::new();
        let source = folder.file("source.csv", "value\n1\n");
        let drive = source
            .to_str()
            .unwrap()
            .strip_prefix(r"\\?\")
            .expect("the canonical path uses a verbatim prefix");

        let identity = SourceIdentity::observe(&source).expect("a source under a verbatim root");
        assert_eq!(SourceIdentity::observe(Path::new(drive)), Some(identity));
        assert!(SourceVersion::observe(Path::new(&format!("{drive}:stream"))).is_none());
    }

    #[cfg(windows)]
    #[test]
    fn an_open_source_writer_disables_reuse_until_it_closes() {
        use std::io::Write;

        let folder = Folder::new();
        let path = folder.file("source.csv", "value\n1\n");
        assert!(SourceIdentity::observe(&path).is_some());
        let mut writer = fs::OpenOptions::new().write(true).open(&path).unwrap();
        writer.write_all(b"value\n2\n").unwrap();
        assert!(SourceIdentity::observe(&path).is_none());
        drop(writer);
        assert!(SourceIdentity::observe(&path).is_some());
        assert_eq!(fs::read_to_string(&path).unwrap(), "value\n2\n");
    }

    #[cfg(windows)]
    #[test]
    fn a_verbatim_name_that_scans_as_a_different_file_is_ineligible() {
        let folder = Folder::new();
        let normal = folder.file("source.csv", "value\n1\n");
        let verbatim_only = folder.file("source.csv ", "value\n2\n");

        assert_ne!(
            fs::read(&normal).unwrap(),
            fs::read(&verbatim_only).unwrap()
        );
        assert!(SourceIdentity::observe(&normal).is_some());
        assert!(SourceIdentity::observe(&verbatim_only).is_none());
    }

    #[test]
    fn a_remote_location_is_not_a_source() {
        assert!(SourceIdentity::observe(Path::new("https://example.invalid/source.csv")).is_none());
    }
}
