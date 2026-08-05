//! Corpus-directory-level checks (CO-REQ-8: "The manifest set is the
//! corpus; a fixture without a valid manifest is not in the corpus
//! (CI-enforced)."). This module is what actually enforces that sentence:
//! it cross-checks each manifest's schema (`manifest.rs`) *and* its
//! relationship to the real bytes on disk -- the sha256 hash match, the
//! `bucket`/`id` fields matching the manifest's real location, fixture
//! files with no manifest, manifests with no fixture file, and duplicate
//! ids across the whole corpus tree.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::json::parse as parse_json;
use crate::manifest::{validate_schema, ManifestSummary};
use crate::sha256::sha256_hex;

const MANIFEST_SUFFIX: &str = ".manifest.json";

/// One manifest that passed CO-REQ-8 schema validation *and* every
/// structural cross-check (bucket/id match its real location, sha256
/// matches the real fixture bytes, a fixture file actually exists).
#[derive(Debug, Clone)]
pub struct ValidatedFixture {
    pub summary: ManifestSummary,
    pub manifest_path: PathBuf,
    pub fixture_path: PathBuf,
}

/// A manifest that at least parsed and passed CO-REQ-8 *schema*
/// validation, regardless of whether it also passed the structural
/// cross-checks. Kept separately so corpus-wide checks that only need the
/// declared `id` (duplicate-id detection) are not blinded by an unrelated
/// structural defect in one of the two colliding manifests -- see
/// `find_duplicate_ids`'s own doc comment.
#[derive(Debug, Clone)]
struct ParsedManifest {
    summary: ManifestSummary,
    manifest_path: PathBuf,
}

/// Validates every `*.manifest.json` file directly inside `bucket_dir`
/// (non-recursive -- matches the corpus's current flat-per-bucket layout)
/// against CO-REQ-8's schema, and cross-checks each against its sibling
/// fixture file. Returns the fixtures that passed everything and a list of
/// every problem found across the whole directory (schema violations,
/// hash mismatches, orphaned files in either direction, structural
/// mismatches). This function never stops at the first problem: a single
/// call reports the full defect list for the directory, which is what a
/// CI gate needs to be useful in one pass.
pub fn validate_bucket_dir(bucket_dir: &Path) -> (Vec<ValidatedFixture>, Vec<String>) {
    let (_parsed, ok, errors) = scan_bucket_dir(bucket_dir);
    (ok, errors)
}

/// Same scan as `validate_bucket_dir`, additionally returning every
/// schema-valid manifest's `(id, manifest_path)` regardless of structural
/// cleanliness -- the input `validate_corpus_root`'s duplicate-id check
/// needs.
fn scan_bucket_dir(bucket_dir: &Path) -> (Vec<ParsedManifest>, Vec<ValidatedFixture>, Vec<String>) {
    let mut parsed = Vec::new();
    let mut ok = Vec::new();
    let mut errors = Vec::new();

    let bucket_name = match bucket_dir.file_name().and_then(|n| n.to_str()) {
        Some(n) => n.to_string(),
        None => {
            errors.push(format!(
                "{}: cannot determine bucket directory name",
                bucket_dir.display()
            ));
            return (parsed, ok, errors);
        }
    };

    let entries = match fs::read_dir(bucket_dir) {
        Ok(e) => e,
        Err(err) => {
            errors.push(format!(
                "{}: cannot read directory: {err}",
                bucket_dir.display()
            ));
            return (parsed, ok, errors);
        }
    };

    // stem -> (manifest path?, fixture path?) -- BTreeMap keeps the report
    // in deterministic, sorted-by-stem order regardless of directory
    // iteration order (ARCH-REQ-18 determinism convention: no HashMap).
    let mut by_stem: BTreeMap<String, (Option<PathBuf>, Option<PathBuf>)> = BTreeMap::new();

    for entry in entries {
        let entry = match entry {
            Ok(e) => e,
            Err(err) => {
                errors.push(format!(
                    "{}: directory read error: {err}",
                    bucket_dir.display()
                ));
                continue;
            }
        };
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let file_name = match path.file_name().and_then(|n| n.to_str()) {
            Some(n) => n.to_string(),
            None => {
                errors.push(format!("{}: non-UTF-8 file name", path.display()));
                continue;
            }
        };
        let file_name = file_name.as_str();
        if let Some(stem) = file_name.strip_suffix(MANIFEST_SUFFIX) {
            by_stem.entry(stem.to_string()).or_default().0 = Some(path);
        } else {
            let stem = Path::new(file_name)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or(file_name)
                .to_string();
            by_stem.entry(stem).or_default().1 = Some(path);
        }
    }

    for (stem, (manifest_path, fixture_path)) in by_stem {
        let (manifest_path, fixture_path) = match (manifest_path, fixture_path) {
            (Some(m), Some(f)) => (m, f),
            (Some(m), None) => {
                errors.push(format!(
                    "{}: dangling manifest -- no fixture file named \"{stem}.*\" beside it",
                    m.display()
                ));
                continue;
            }
            (None, Some(f)) => {
                errors.push(format!(
                    "{}: orphan fixture -- no \"{stem}{MANIFEST_SUFFIX}\" beside it \
                     (CO-REQ-8: a fixture without a valid manifest is not in the corpus)",
                    f.display()
                ));
                continue;
            }
            (None, None) => {
                unreachable!("by_stem only ever gets entries with at least one side set")
            }
        };

        let (summary_opt, mut errs) =
            validate_one(&manifest_path, &fixture_path, &bucket_name, &stem);
        let clean = errs.is_empty();
        errors.append(&mut errs);
        if let Some(summary) = summary_opt {
            parsed.push(ParsedManifest {
                summary: summary.clone(),
                manifest_path: manifest_path.clone(),
            });
            if clean {
                ok.push(ValidatedFixture {
                    summary,
                    manifest_path,
                    fixture_path,
                });
            }
        }
    }

    (parsed, ok, errors)
}

/// Validates one manifest/fixture pair. Returns `(Some(summary), errors)`
/// whenever the manifest at least passed CO-REQ-8 *schema* validation --
/// `errors` may still be non-empty in that case (a structural defect: wrong
/// bucket, wrong id, hash mismatch, unreadable fixture). Returns
/// `(None, errors)` only when schema validation itself failed (no summary
/// to build at all).
fn validate_one(
    manifest_path: &Path,
    fixture_path: &Path,
    bucket_name: &str,
    stem: &str,
) -> (Option<ManifestSummary>, Vec<String>) {
    let text = match fs::read_to_string(manifest_path) {
        Ok(t) => t,
        Err(err) => {
            return (
                None,
                vec![format!(
                    "{}: cannot read manifest: {err}",
                    manifest_path.display()
                )],
            )
        }
    };
    let doc = match parse_json(&text) {
        Ok(d) => d,
        Err(err) => return (None, vec![format!("{}: {err}", manifest_path.display())]),
    };
    let summary = match validate_schema(&doc) {
        Ok(s) => s,
        Err(errs) => {
            return (
                None,
                errs.into_iter()
                    .map(|e| format!("{}: {e}", manifest_path.display()))
                    .collect(),
            );
        }
    };

    let mut errors = Vec::new();

    // Structural checks: the manifest's own claims about where it lives
    // must match where it actually lives (not just "some bucket field is
    // present", but "this bucket field is *this* directory").
    if summary.bucket != bucket_name {
        errors.push(format!(
            "{}: bucket field is \"{}\" but the manifest lives under \"{bucket_name}\"",
            manifest_path.display(),
            summary.bucket
        ));
    }
    let expected_id = format!("{bucket_name}/{stem}");
    if summary.id != expected_id {
        errors.push(format!(
            "{}: id field is \"{}\", expected \"{expected_id}\" (bucket/filename-stem)",
            manifest_path.display(),
            summary.id
        ));
    }

    // The hash-match half of the spec's own "manifest CI validation
    // (schema + hash match)" test-plan bullet: recompute the fixture's
    // real sha256 and compare against what the manifest claims.
    match fs::read(fixture_path) {
        Ok(bytes) => {
            let actual = sha256_hex(&bytes);
            if actual != summary.sha256 {
                errors.push(format!(
                    "{}: sha256 mismatch -- manifest says {}, fixture file \"{}\" actually hashes to {actual}",
                    manifest_path.display(),
                    summary.sha256,
                    fixture_path.display()
                ));
            }
        }
        Err(err) => {
            errors.push(format!(
                "{}: cannot read fixture file: {err}",
                fixture_path.display()
            ));
        }
    }

    (Some(summary), errors)
}

/// Reports every `id` value claimed by more than one manifest.
///
/// Deliberately takes the *schema-valid* set (every manifest that at least
/// parsed as a well-formed CO-REQ-8 document), not only the *fully clean*
/// set: a duplicate id is a defect in its own right regardless of whether
/// one of the colliding manifests also has an unrelated structural
/// problem (e.g. a wrong `bucket` field) -- two independent defects in the
/// same file should not hide each other. This is the corpus-wide analogue
/// of the "overwriting an already-populated value" bug class this
/// project's standing rules call out: an id collision means one fixture's
/// identity silently shadows another's in any id-keyed lookup.
fn find_duplicate_ids(parsed: &[ParsedManifest]) -> Vec<String> {
    let mut errors = Vec::new();
    let mut seen_ids: BTreeMap<String, PathBuf> = BTreeMap::new();
    for entry in parsed {
        match seen_ids.get(&entry.summary.id) {
            Some(prior) => errors.push(format!(
                "duplicate manifest id \"{}\": {} and {}",
                entry.summary.id,
                prior.display(),
                entry.manifest_path.display()
            )),
            None => {
                seen_ids.insert(entry.summary.id.clone(), entry.manifest_path.clone());
            }
        }
    }
    errors
}

/// Validates every bucket directory directly under `corpus_root`
/// (`corpus/00_smoke`, a future `corpus/01_...`, etc.) and additionally
/// runs `find_duplicate_ids` across the whole tree.
pub fn validate_corpus_root(corpus_root: &Path) -> (Vec<ValidatedFixture>, Vec<String>) {
    let mut all_parsed = Vec::new();
    let mut all_ok = Vec::new();
    let mut all_errors = Vec::new();

    let entries = match fs::read_dir(corpus_root) {
        Ok(e) => e,
        Err(err) => {
            all_errors.push(format!(
                "{}: cannot read corpus root: {err}",
                corpus_root.display()
            ));
            return (all_ok, all_errors);
        }
    };

    let mut bucket_dirs: Vec<PathBuf> = entries
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    bucket_dirs.sort();

    for bucket_dir in bucket_dirs {
        let (mut parsed, mut ok, mut errs) = scan_bucket_dir(&bucket_dir);
        all_parsed.append(&mut parsed);
        all_ok.append(&mut ok);
        all_errors.append(&mut errs);
    }

    all_errors.append(&mut find_duplicate_ids(&all_parsed));

    (all_ok, all_errors)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::atomic::{AtomicU64, Ordering};

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    /// A scratch directory under the OS temp dir, cleaned up on drop.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(label: &str) -> Self {
            let n = COUNTER.fetch_add(1, Ordering::SeqCst);
            let pid = std::process::id();
            let dir = std::env::temp_dir().join(format!("xenon-corpus-test-{label}-{pid}-{n}"));
            fs::create_dir_all(&dir).expect("create temp dir");
            TempDir(dir)
        }

        fn path(&self) -> &Path {
            &self.0
        }

        /// A bucket subdirectory named exactly `bucket` -- so a manifest's
        /// own `bucket`/`id` fields can genuinely match where it lives,
        /// instead of colliding with this helper's own randomly-named
        /// scratch directory.
        fn bucket(&self, bucket: &str) -> PathBuf {
            let dir = self.0.join(bucket);
            fs::create_dir_all(&dir).expect("create bucket dir");
            dir
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn write_valid_pair(bucket_dir: &Path, stem: &str, bucket: &str) {
        let fixture_bytes = format!("fixture bytes for {stem}").into_bytes();
        let sha = sha256_hex(&fixture_bytes);
        fs::write(bucket_dir.join(format!("{stem}.pptx")), &fixture_bytes).unwrap();
        let manifest = format!(
            r#"{{
              "id": "{bucket}/{stem}",
              "sha256": "{sha}",
              "bucket": "{bucket}",
              "source": {{ "kind": "synthetic" }},
              "licence": {{ "terms_ref": "test" }},
              "redistributable": true,
              "sensitivity": "none",
              "oracle": "invariant",
              "feature_tags": [],
              "expected": {{ "behavior_ref": "test" }},
              "added": "2026-08-05"
            }}"#
        );
        fs::write(bucket_dir.join(format!("{stem}.manifest.json")), manifest).unwrap();
    }

    #[test]
    fn a_clean_bucket_validates_with_no_errors() {
        let tmp = TempDir::new("clean");
        let bucket_dir = tmp.bucket("00_test");
        write_valid_pair(&bucket_dir, "alpha", "00_test");
        write_valid_pair(&bucket_dir, "beta", "00_test");
        let (ok, errors) = validate_bucket_dir(&bucket_dir);
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(ok.len(), 2);
    }

    #[test]
    fn detects_orphan_fixture_with_no_manifest() {
        let tmp = TempDir::new("orphan-fixture");
        let bucket_dir = tmp.bucket("00_test");
        write_valid_pair(&bucket_dir, "alpha", "00_test");
        fs::write(bucket_dir.join("stray.pptx"), b"nobody manifests me").unwrap();
        let (_, errors) = validate_bucket_dir(&bucket_dir);
        assert!(
            errors.iter().any(|e| e.contains("orphan fixture")),
            "{errors:?}"
        );
    }

    #[test]
    fn detects_dangling_manifest_with_no_fixture() {
        let tmp = TempDir::new("dangling-manifest");
        let bucket_dir = tmp.bucket("00_test");
        write_valid_pair(&bucket_dir, "alpha", "00_test");
        write_valid_pair(&bucket_dir, "ghost", "00_test");
        fs::remove_file(bucket_dir.join("ghost.pptx")).unwrap();
        let (_, errors) = validate_bucket_dir(&bucket_dir);
        assert!(
            errors.iter().any(|e| e.contains("dangling manifest")),
            "{errors:?}"
        );
    }

    #[test]
    fn detects_sha256_mismatch_against_real_bytes() {
        let tmp = TempDir::new("hash-mismatch");
        let bucket_dir = tmp.bucket("00_test");
        write_valid_pair(&bucket_dir, "alpha", "00_test");
        // Tamper with the fixture bytes after the manifest was written --
        // this is exactly the "engine output changed but nobody re-baselined
        // the manifest" bug class CO-REQ-8's hash match exists to catch.
        fs::write(bucket_dir.join("alpha.pptx"), b"tampered bytes").unwrap();
        let (ok, errors) = validate_bucket_dir(&bucket_dir);
        assert!(ok.is_empty());
        assert!(
            errors.iter().any(|e| e.contains("sha256 mismatch")),
            "{errors:?}"
        );
    }

    #[test]
    fn detects_bucket_field_mismatch() {
        let tmp = TempDir::new("bucket-mismatch");
        let bucket_dir = tmp.bucket("00_test");
        // Manifest claims a bucket that is not the directory it lives in.
        write_valid_pair(&bucket_dir, "alpha", "99_wrong_bucket");
        let (ok, errors) = validate_bucket_dir(&bucket_dir);
        assert!(ok.is_empty());
        assert!(
            errors.iter().any(|e| e.contains("bucket field")),
            "{errors:?}"
        );
    }

    #[test]
    fn detects_duplicate_ids_across_buckets() {
        let root = TempDir::new("dup-id-root");
        let bucket_a = root.bucket("00_a");
        let bucket_b = root.bucket("00_b");
        // `bucket_b/alpha` correctly names its own bucket ("00_b" matches
        // its real directory) but, via a copy-paste error, claims the same
        // `id` as `bucket_a/alpha` ("00_a/alpha") instead of "00_b/alpha".
        // That id collision must be reported on its own, independent of
        // the (also-real, separately reported) id-format defect it causes.
        write_valid_pair(&bucket_a, "alpha", "00_a");
        let stray = format!(
            r#"{{
              "id": "00_a/alpha",
              "sha256": "{}",
              "bucket": "00_b",
              "source": {{ "kind": "synthetic" }},
              "licence": {{ "terms_ref": "test" }},
              "redistributable": true,
              "sensitivity": "none",
              "oracle": "invariant",
              "feature_tags": [],
              "expected": {{ "behavior_ref": "test" }},
              "added": "2026-08-05"
            }}"#,
            sha256_hex(b"fixture bytes for alpha (b copy)")
        );
        fs::write(
            bucket_b.join("alpha.pptx"),
            b"fixture bytes for alpha (b copy)",
        )
        .unwrap();
        fs::write(bucket_b.join("alpha.manifest.json"), stray).unwrap();

        let (_, errors) = validate_corpus_root(root.path());
        assert!(
            errors.iter().any(|e| e.contains("duplicate manifest id")),
            "{errors:?}"
        );
    }

    #[test]
    fn real_00_smoke_corpus_validates_clean() {
        // The actual end-to-end proof: every fixture checked into
        // corpus/00_smoke today must pass schema + hash + structural
        // validation with zero errors.
        let corpus_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("corpus");
        let (ok, errors) = validate_corpus_root(&corpus_root);
        assert!(errors.is_empty(), "{errors:?}");
        assert!(
            ok.len() >= 4,
            "expected at least the 4 known 00_smoke fixtures, got {}",
            ok.len()
        );
        let ids: Vec<&str> = ok.iter().map(|f| f.summary.id.as_str()).collect();
        assert!(ids.contains(&"00_smoke/minimal"), "{ids:?}");
        assert!(ids.contains(&"00_smoke/one-title"), "{ids:?}");
        assert!(ids.contains(&"00_smoke/three-slides"), "{ids:?}");
        assert!(ids.contains(&"00_smoke/ascii-text"), "{ids:?}");
    }
}
