//! Deciding whether a source file is still the file that was observed.
//!
//! A source is one regular file named by a canonical absolute path. Its identity is the file's
//! device, inode, size and timestamps together with the device and inode of every directory
//! that resolves the path, so a file or a directory swapped for another cannot be mistaken for
//! the original. Its version adds the change time of each of those directories, which a
//! transient swap moves even when the original returns. Each observation reads one stamp per
//! component, without listing a directory or reading the file, and does not lock the path
//! against a later change.
//!
//! The stamps use the device, inode and change time that Unix gives. Other systems give none,
//! so no source is observed there.

use std::path::Path;

/// The identity of a source file and of the directories that resolve its path.
///
/// Two identities are equal when the same file at the same size and times is reached through
/// the same directories. A directory's change time is not part of it, so later changes under a
/// directory, such as a sibling added beside the file, do not disturb it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct SourceIdentity {
    file: Stat,
    parents: Vec<(u64, u64)>,
}

impl SourceIdentity {
    /// The identity of the file at `path`, or `None` when `path` is not a canonical absolute
    /// path to a regular file, names a pattern, or was changed while it was observed.
    pub(crate) fn observe(path: &Path) -> Option<Self> {
        SourceVersion::observe(path).map(|version| version.identity)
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
        observe_path(path)
    }

    pub(crate) const fn identity(&self) -> &SourceIdentity {
        &self.identity
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Stat {
    device: u64,
    inode: u64,
    size: u64,
    modified: (i64, i64),
    changed: (i64, i64),
}

#[cfg(unix)]
fn observe_path(path: &Path) -> Option<SourceVersion> {
    use std::fs::{Metadata, symlink_metadata};
    use std::os::unix::fs::MetadataExt;

    fn stamp(meta: &Metadata) -> Option<Stat> {
        let changed = (meta.ctime(), meta.ctime_nsec());
        if meta.ino() == 0 || changed == (0, 0) {
            return None;
        }
        Some(Stat {
            device: meta.dev(),
            inode: meta.ino(),
            size: meta.len(),
            modified: (meta.mtime(), meta.mtime_nsec()),
            changed,
        })
    }

    // A scan pattern or a remote location can refer to inputs other than the file a stamp sees.
    // The scan uses the configured path, and an alias can be retargeted during a read and
    // restored before the next check, so only the canonical component path is observed.
    if !path.is_absolute()
        || path.to_str()?.contains(['*', '?', '[', ']', '{', '}'])
        || path.canonicalize().ok()?.as_os_str() != path.as_os_str()
    {
        return None;
    }
    let meta = symlink_metadata(path).ok()?;
    if !meta.is_file() || meta.modified().is_err() {
        return None;
    }
    let initial = stamp(&meta)?;
    let mut parents = Vec::new();
    let mut ancestor_changes = Vec::new();
    for parent in path.ancestors().skip(1) {
        let meta = symlink_metadata(parent).ok()?;
        if !meta.is_dir() {
            return None;
        }
        let stamp = stamp(&meta)?;
        parents.push((stamp.device, stamp.inode));
        ancestor_changes.push(stamp.changed);
    }
    // The file is read again after its directories, so a replacement made while they were read
    // is not observed as the original.
    let file_after = symlink_metadata(path).ok()?;
    if !file_after.is_file() || stamp(&file_after)? != initial {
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

#[cfg(not(unix))]
fn observe_path(_path: &Path) -> Option<SourceVersion> {
    None
}

/// The parent folders under `tmp/` in which the core's and the host's tests make the source
/// files they stamp. A stamp records the change time of every directory on a file's path,
/// `tmp/` among them, and making one of these parents changes `tmp/`. Every fixture therefore
/// makes all of them before it stamps anything, so that on a fresh checkout no test makes a
/// parent under a file another test, in this process or the host's, has already stamped. The
/// host's tests keep the same list.
#[cfg(all(test, unix))]
pub(crate) const FIXTURE_PARENTS: [&str; 3] = [
    "tmp/source-stamp-fixtures",
    "tmp/core-working-input-fixtures",
    "tmp/working-input-fixtures",
];

/// Makes every folder in [`FIXTURE_PARENTS`] and returns the checkout's root.
#[cfg(all(test, unix))]
pub(crate) fn make_fixture_parents() -> &'static Path {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    for parent in FIXTURE_PARENTS {
        std::fs::create_dir_all(root.join(parent)).expect("a fixture parent");
    }
    root
}

#[cfg(all(test, unix))]
mod tests {
    use std::fs::{self, FileTimes};
    use std::os::unix::fs::symlink;
    use std::path::PathBuf;

    use super::*;

    struct Folder(PathBuf);

    impl Folder {
        fn new() -> Self {
            // Under a folder of its own, so that nothing made in the system's temporary
            // folder changes the change time of a directory the stamps read.
            let parent = make_fixture_parents().join("tmp/source-stamp-fixtures");
            let path = parent.join(format!(
                "{}-{:?}",
                std::process::id(),
                std::thread::current().id()
            ));
            fs::create_dir_all(&path).expect("a fixture directory");
            Self(
                path.canonicalize()
                    .expect("the canonical fixture directory"),
            )
        }

        fn file(&self, name: &str, contents: &str) -> PathBuf {
            let path = self.0.join(name);
            fs::write(&path, contents).expect("a fixture file");
            path
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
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
        assert_ne!(before, after);
    }

    #[test]
    fn a_restored_directory_keeps_the_identity_and_changes_the_version() {
        let folder = Folder::new();
        let parent = folder.0.join("parent");
        let replacement = folder.0.join("replacement");
        let held = folder.0.join("held");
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
        assert_ne!(before.ancestor_changes, after.ancestor_changes);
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
        let alias = folder.0.join("alias.csv");
        symlink(&source, &alias).expect("a file alias");
        let directory_alias = folder.0.join("directory-alias");
        symlink(&folder.0, &directory_alias).expect("a directory alias");
        let through_directory = directory_alias.join("source.csv");
        let pattern = folder.0.join("*.csv");
        let missing = folder.0.join("missing.csv");

        assert!(SourceIdentity::observe(&source).is_some());
        assert!(SourceIdentity::observe(&alias).is_none());
        assert!(SourceIdentity::observe(&through_directory).is_none());
        assert!(SourceIdentity::observe(&folder.0).is_none());
        assert!(SourceIdentity::observe(&pattern).is_none());
        assert!(SourceIdentity::observe(&missing).is_none());
        assert!(SourceIdentity::observe(Path::new("source.csv")).is_none());
        assert!(SourceIdentity::observe(Path::new("")).is_none());
    }

    #[test]
    fn a_remote_location_is_not_a_source() {
        assert!(SourceIdentity::observe(Path::new("https://example.invalid/source.csv")).is_none());
    }
}
