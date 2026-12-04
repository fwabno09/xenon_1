//! Earlier versions of a presentation's file: the copies kept before the
//! file is written over, which of them belong to which file, and which
//! are let go when there are too many.
//!
//! **A version is a whole copy of the file as it stood**, in the data
//! folder's `backups`, never beside the presentation. Its name starts with
//! a number -- the second the file was last changed before the copy was
//! made, so the number says when the presentation looked like this -- then
//! the key of the file it is a version of ([`recent::key_of`], so two files
//! called `talk.pptx` in two folders keep their histories apart), then the
//! file's own name, for a person looking in the folder.
//!
//! Copies made before versions were filed by path have no key in their
//! name. They are still listed, for a file of the same name: they are the
//! history people already have.
//!
//! **Nothing here reads a presentation.** A version is bytes on disk, kept
//! and handed back whole; what is in them is the engine's to say
//! ([`crate::version_routes`] asks it).

use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use crate::recent;

/// How many versions of one file are kept.
pub(crate) const MAX_PER_FILE: usize = 30;

/// How many bytes the versions of one file may come to. Fewer than
/// [`MAX_PER_FILE`] are kept of a file large enough to pass this (thirty
/// copies of a 100 MB presentation would be 3 GB), but never fewer than
/// [`MIN_PER_FILE`].
const MAX_BYTES_PER_FILE: u64 = 1024 * 1024 * 1024;

/// The fewest versions of a file that its size alone can leave it with.
const MIN_PER_FILE: usize = 3;

/// How many versions are kept of every file together, and how many bytes
/// they may come to: a ceiling on what the folder can grow to on a
/// machine where many presentations are edited. The oldest versions of
/// other files go first.
const MAX_IN_ALL: usize = 200;
const MAX_BYTES_IN_ALL: u64 = 4 * 1024 * 1024 * 1024;

/// A session keeps another version of the file it saves over once this
/// long has passed since it last kept one: ten minutes.
pub(crate) const KEEP_EVERY_SECS: u64 = 600;

/// The folder inside the data folder that holds the versions.
const FOLDER: &str = "backups";

/// A time before which no file's "last changed" is believed (the year
/// 2000): a copy whose own date was lost shows the number in its name.
const EARLIEST_BELIEVED: u64 = 946_684_800;

/// One kept version of a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Version {
    /// The number its name starts with: what the page calls it by.
    pub(crate) id: u64,
    /// When the file was as this version has it, in seconds since the
    /// Unix epoch.
    pub(crate) when: u64,
    /// Where the copy is.
    pub(crate) path: PathBuf,
    /// How large it is.
    pub(crate) bytes: u64,
}

/// What a file's versions are filed under: the key of its path, and its
/// name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Owner {
    key: String,
    leaf: String,
}

/// `path` as its versions are filed: resolved, so that one file reached by
/// two spellings has one history. A file that is not there any more (it
/// was deleted, which is when its versions matter most) is resolved through
/// the folder it was in.
fn resolved(path: &Path) -> String {
    let raw = path.to_string_lossy().into_owned();
    if path.exists() {
        return recent::normalise(&raw);
    }
    match (path.parent(), path.file_name()) {
        (Some(dir), Some(leaf)) if dir.is_dir() => {
            Path::new(&recent::normalise(&dir.to_string_lossy()))
                .join(leaf)
                .to_string_lossy()
                .into_owned()
        }
        _ => raw,
    }
}

/// What the versions of the file at `path` are filed under.
pub(crate) fn owner_of(path: &Path) -> Owner {
    Owner {
        key: recent::key_of(&resolved(path)),
        leaf: path.file_name().map_or_else(
            || "presentation.pptx".to_string(),
            |n| n.to_string_lossy().into_owned(),
        ),
    }
}

/// What a name in the versions folder says.
struct Named<'a> {
    id: u64,
    /// Absent from names written before versions were filed by path.
    key: Option<&'a str>,
    leaf: &'a str,
}

/// Read a name in the versions folder; `None` for anything that is not a
/// version (a stray file, a name that does not start with a number).
fn parse_name(name: &str) -> Option<Named<'_>> {
    let (digits, rest) = name.split_once(' ')?;
    if digits.is_empty() || digits.len() > 12 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let id = digits.parse().ok()?;
    if let Some((key, leaf)) = rest.split_once(' ') {
        if recent::is_key(key) && !leaf.is_empty() {
            return Some(Named {
                id,
                key: Some(key),
                leaf,
            });
        }
    }
    (!rest.is_empty()).then_some(Named {
        id,
        key: None,
        leaf: rest,
    })
}

/// The name a version of `owner`'s file is kept under.
fn name_for(id: u64, owner: &Owner) -> String {
    format!("{id} {} {}", owner.key, owner.leaf)
}

/// Whether a name in the folder is a version of `owner`'s file. A name
/// with a key is told by the key alone; an older name by the file's name,
/// compared as the filesystem compares names.
fn is_of(named: &Named<'_>, owner: &Owner) -> bool {
    match named.key {
        Some(key) => key.eq_ignore_ascii_case(&owner.key),
        None if cfg!(windows) => named.leaf.eq_ignore_ascii_case(&owner.leaf),
        None => named.leaf == owner.leaf,
    }
}

/// When a file was last changed, in seconds since the Unix epoch.
fn modified_unix(meta: &std::fs::Metadata) -> Option<u64> {
    let secs = meta
        .modified()
        .ok()?
        .duration_since(UNIX_EPOCH)
        .ok()?
        .as_secs();
    (secs > EARLIEST_BELIEVED).then_some(secs)
}

/// Where versions are kept, or `None` on a machine with no data folder.
fn folder() -> Option<PathBuf> {
    recent::data_dir().map(|dir| dir.join(FOLDER))
}

/// Every version in `dir` that `keep` says is wanted, newest first.
fn list_where(dir: &Path, keep: &dyn Fn(&Named<'_>) -> bool) -> Vec<Version> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<Version> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            let named = parse_name(&name)?;
            if !keep(&named) {
                return None;
            }
            let meta = entry.metadata().ok().filter(std::fs::Metadata::is_file)?;
            // A copy carries the date of what it is a copy of where the
            // system keeps that; the number in the name is never later.
            let when = modified_unix(&meta).map_or(named.id, |m| m.min(named.id));
            Some(Version {
                id: named.id,
                when,
                path: entry.path(),
                bytes: meta.len(),
            })
        })
        .collect();
    out.sort_by(|a, b| b.when.cmp(&a.when).then(b.id.cmp(&a.id)));
    out
}

/// The versions kept of the file at `path`, newest first.
pub(crate) fn list_for(path: &Path) -> Vec<Version> {
    let Some(dir) = folder() else {
        return Vec::new();
    };
    let owner = owner_of(path);
    list_where(&dir, &|named| is_of(named, &owner))
}

/// The version of the file at `path` that the page calls `id`.
pub(crate) fn find(path: &Path, id: u64) -> Option<Version> {
    list_for(path).into_iter().find(|v| v.id == id)
}

/// Whether one of `kept` holds exactly what the file at `path` holds.
fn already_kept(path: &Path, len: u64, kept: &[Version]) -> bool {
    let same_size: Vec<&Version> = kept.iter().filter(|v| v.bytes == len).collect();
    if same_size.is_empty() {
        return false;
    }
    let Ok(bytes) = std::fs::read(path) else {
        return false;
    };
    same_size
        .iter()
        .any(|v| std::fs::read(&v.path).is_ok_and(|other| other == bytes))
}

/// Keep a copy of the file at `path` as a version of it, before it is
/// written over. `Ok(None)` when there is nothing to keep or nowhere to
/// keep it (no file there, no data folder), and when a version with these
/// very contents is already kept: restoring a version and changing nothing
/// must not fill the list with copies of it.
///
/// # Errors
/// When there is a file and a data folder and the copy could not be made:
/// the caller then does not write over the file.
pub(crate) fn keep(path: &Path) -> Result<Option<PathBuf>, String> {
    if !path.is_file() {
        return Ok(None);
    }
    let Some(dir) = folder() else {
        return Ok(None);
    };
    std::fs::create_dir_all(&dir).map_err(|e| format!("cannot make {}: {e}", dir.display()))?;
    let owner = owner_of(path);
    let meta = std::fs::metadata(path)
        .map_err(|e| format!("cannot keep a version of {}: {e}", owner.leaf))?;
    let kept = list_where(&dir, &|named| is_of(named, &owner));
    if already_kept(path, meta.len(), &kept) {
        return Ok(None);
    }
    // Named by when the file was last changed: that is when the
    // presentation looked like this. A clock that has since been set back
    // must not date a version in the future.
    let now = recent::now_unix();
    let changed = modified_unix(&meta).filter(|m| *m <= now).unwrap_or(now);
    // The number is also what the page calls the version by, and what
    // orders versions of the same second: so no two of one file share
    // it, and this one's is above every other of its second (a number
    // freed by a version let go is not taken up again below them).
    let mut id = kept
        .iter()
        .filter(|v| v.when == changed)
        .map(|v| v.id + 1)
        .fold(changed, u64::max);
    while kept.iter().any(|v| v.id == id) || dir.join(name_for(id, &owner)).exists() {
        id += 1;
    }
    let dest = dir.join(name_for(id, &owner));
    std::fs::copy(path, &dest)
        .map_err(|e| format!("cannot keep a version of {}: {e}", owner.leaf))?;
    thin(&dir, &owner);
    Ok(Some(dest))
}

/// Which of `whens` (oldest first) to let go so that `cap` are left.
///
/// One at a time, the version that adds least to the way back **for its
/// age**: the one whose two neighbours are closest together in time,
/// measured against how long before the newest version it is. So what is
/// kept is dense near now and sparse further back -- ten minutes apart
/// for the last hour, hours apart for last week, days apart for last
/// season -- which is how far apart the versions someone goes looking for
/// tend to be. A long sitting thins its own earlier part first and does
/// not push last month's versions off the end. The oldest and the newest
/// are never let go.
pub(crate) fn to_let_go(whens: &[u64], cap: usize) -> Vec<usize> {
    let mut left: Vec<usize> = (0..whens.len()).collect();
    let mut gone = Vec::new();
    let Some(&newest) = whens.last() else {
        return gone;
    };
    while left.len() > cap.max(2) {
        let mut crowded = 1;
        // The least "gap between neighbours / age" so far, as a fraction
        // (gap, age); it starts above every real one.
        let mut least: (u128, u128) = (1, 0);
        for at in 1..left.len() - 1 {
            let gap = u128::from(whens[left[at + 1]].saturating_sub(whens[left[at - 1]]));
            let age = u128::from(newest.saturating_sub(whens[left[at]]).max(1));
            if gap.saturating_mul(least.1) < least.0.saturating_mul(age) {
                least = (gap, age);
                crowded = at;
            }
        }
        gone.push(left.remove(crowded));
    }
    gone
}

/// [`to_let_go`], letting more go while what is left comes to more than
/// `budget` bytes -- down to [`MIN_PER_FILE`] versions and no further.
fn to_let_go_within(whens: &[u64], sizes: &[u64], cap: usize, budget: u64) -> Vec<usize> {
    let total: u64 = sizes.iter().sum();
    let mut cap = cap;
    loop {
        let gone = to_let_go(whens, cap);
        let freed: u64 = gone.iter().map(|at| sizes[*at]).sum();
        if total.saturating_sub(freed) <= budget || cap <= MIN_PER_FILE {
            return gone;
        }
        cap -= 1;
    }
}

/// After a version of `owner`'s file was kept: no more than
/// [`MAX_PER_FILE`] of that file nor [`MAX_BYTES_PER_FILE`] of them, and
/// no more than [`MAX_IN_ALL`] versions nor [`MAX_BYTES_IN_ALL`] in the
/// folder, the oldest versions of other files going first.
fn thin(dir: &Path, owner: &Owner) {
    let mut own = list_where(dir, &|named| is_of(named, owner));
    own.reverse();
    let whens: Vec<u64> = own.iter().map(|v| v.when).collect();
    let sizes: Vec<u64> = own.iter().map(|v| v.bytes).collect();
    let gone = to_let_go_within(&whens, &sizes, MAX_PER_FILE, MAX_BYTES_PER_FILE);
    for at in &gone {
        let _ = std::fs::remove_file(&own[*at].path);
    }
    let freed: u64 = gone.iter().map(|at| sizes[*at]).sum();
    let mut count = own.len() - gone.len();
    let mut bytes = sizes.iter().sum::<u64>().saturating_sub(freed);
    let mut others = list_where(dir, &|named| !is_of(named, owner));
    count += others.len();
    bytes = bytes.saturating_add(others.iter().map(|v| v.bytes).sum());
    while count > MAX_IN_ALL || bytes > MAX_BYTES_IN_ALL {
        // Newest first, so the oldest is the last.
        let Some(oldest) = others.pop() else {
            break;
        };
        let _ = std::fs::remove_file(&oldest.path);
        count -= 1;
        bytes = bytes.saturating_sub(oldest.bytes);
    }
}

/// The versions of a file follow it to its new name. `was` is what the
/// file was filed under before it was renamed ([`owner_of`], asked while
/// it still had its old name); `now` is where it is.
///
/// Older copies, which are told by the file's name alone, are refiled
/// under the new name's key with the rest: they are the history of the
/// file being renamed as far as anyone can tell.
pub(crate) fn follow_rename(was: &Owner, now: &Path) {
    let Some(dir) = folder() else {
        return;
    };
    let owner = owner_of(now);
    // The same key is the same path (only the case of a letter changed,
    // where that is the same file): the versions are already filed there.
    if owner.key == was.key {
        return;
    }
    let mut taken: Vec<u64> = list_where(&dir, &|named| is_of(named, &owner))
        .iter()
        .map(|v| v.id)
        .collect();
    for version in list_where(&dir, &|named| is_of(named, was)) {
        let mut id = version.id;
        while taken.contains(&id) || dir.join(name_for(id, &owner)).exists() {
            id += 1;
        }
        if std::fs::rename(&version.path, dir.join(name_for(id, &owner))).is_ok() {
            taken.push(id);
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn a_name_says_which_file_and_when() {
        let named = parse_name("1796092442 00aa11bb22cc33dd Solar tour.pptx").unwrap();
        assert_eq!(
            (named.id, named.key, named.leaf),
            (1_796_092_442, Some("00aa11bb22cc33dd"), "Solar tour.pptx")
        );
        // A name from before versions were filed by path: no key, and the
        // file's name may hold spaces of its own.
        let old = parse_name("1796092442 astronomy final-edited.pptx").unwrap();
        assert_eq!(
            (old.id, old.key, old.leaf),
            (1_796_092_442, None, "astronomy final-edited.pptx")
        );
        for stray in [
            "thumbs",
            "notes.txt",
            " 12 a.pptx",
            "12",
            "12 ",
            "x 12 a.pptx",
        ] {
            assert!(parse_name(stray).is_none(), "{stray:?}");
        }
    }

    #[test]
    fn versions_are_told_apart_by_path_and_old_ones_by_name() {
        let owner = Owner {
            key: "00aa11bb22cc33dd".to_string(),
            leaf: "talk.pptx".to_string(),
        };
        let of = |name: &str| is_of(&parse_name(name).unwrap(), &owner);
        assert!(of("5 00aa11bb22cc33dd talk.pptx"));
        assert!(
            of("5 00aa11bb22cc33dd renamed since.pptx"),
            "the key decides"
        );
        assert!(
            !of("5 ffaa11bb22cc33dd talk.pptx"),
            "another folder's talk.pptx"
        );
        assert!(of("5 talk.pptx"), "an older copy, by name");
        assert!(!of("5 other.pptx"));
    }

    #[test]
    fn what_is_let_go_leaves_versions_dense_near_now_and_the_ends_always() {
        // Under the cap: nothing goes.
        assert!(to_let_go(&[10, 20, 30], 3).is_empty());
        // Ten minutes apart all the way: the older of the two in the
        // middle goes, never the oldest or the newest.
        assert_eq!(to_let_go(&[0, 600, 1200, 1800], 3), vec![1]);
        // A week-old version, then a sitting of forty minutes: the
        // sitting's earlier part thins, its last ten minutes and the
        // week-old version stay.
        let whens = [0, 600_000, 600_600, 601_200, 601_800, 602_400];
        assert_eq!(to_let_go(&whens, 4), vec![2, 3]);
        // Months of versions a day apart, then one ten minutes ago: a
        // day-old one goes before the one from ten minutes ago does.
        let day = 86_400;
        let mut whens: Vec<u64> = (0..10).map(|d| d * day).collect();
        whens.extend([9 * day + 3000, 9 * day + 3600]);
        let gone = to_let_go(&whens, 10);
        assert!(!gone.contains(&10), "{gone:?}");
        assert_eq!(gone.len(), 2);
        // All of one second: the first of equals, never the ends.
        assert_eq!(to_let_go(&[5, 5, 5, 5], 3), vec![1]);
        // A cap below two still leaves the two ends.
        assert_eq!(to_let_go(&[1, 2, 3, 4], 0).len(), 2);
        assert!(to_let_go(&[], 30).is_empty());
    }

    #[test]
    fn fewer_versions_are_kept_of_a_very_large_file() {
        let whens = [0, 600, 1200, 1800, 2400, 3000];
        let sizes = [10; 6];
        // Room for all six: the count alone decides.
        assert!(to_let_go_within(&whens, &sizes, 30, 60).is_empty());
        // Room for three and a half: three are left.
        let gone = to_let_go_within(&whens, &sizes, 30, 35);
        assert_eq!(gone.len(), 3);
        assert!(!gone.contains(&0) && !gone.contains(&5), "{gone:?}");
        // Room for none: still the fewest a file is left with.
        assert_eq!(
            to_let_go_within(&whens, &sizes, 30, 0).len(),
            6 - MIN_PER_FILE
        );
    }
}
