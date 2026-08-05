//! xenon-changelog-lint: SPEC-18 "Changelog fragment format" section --
//! mechanical enforcement of the per-PR `changelog/{pr}.md` fragment shape a
//! release assembles into release notes by concatenating per header, newest
//! first. The spec's own words for why this is worth a fail-closed parser
//! rather than a style guideline: "release notes are the most-read prose the
//! project ships and the least-loved to write."
//!
//! Grammar (this crate's own concretization -- the spec names the four
//! headers, the 1-3 user-voiced-line count, and the developer-voice-tell
//! rejection in prose, not as an exact file grammar):
//!
//! ```text
//! ## Added | ## Changed | ## Fixed | ## Security   (line 1, exact, no leading blank)
//! - <user-voiced line>                              (1 to 3 of these, contiguous)
//! - <user-voiced line>
//! ```
//!
//! Trailing blank lines after the last content line are tolerated (editors
//! routinely end a file with one); every other departure from that shape is
//! a lint failure, not a warning -- a fragment either has the shape the
//! release-assembly step depends on, or it doesn't.
#![forbid(unsafe_code)]

use std::fmt;

/// The four permitted header lines, in the exact form they must appear.
pub const HEADERS: [&str; 4] = ["## Added", "## Changed", "## Fixed", "## Security"];

/// Substrings (checked case-insensitively) that mark a line as written in
/// developer voice rather than the user-voiced prose the spec requires
/// ("`verify` now reports ..." not "refactored the ...").
const DEVELOPER_VOICE_TELLS: [&str; 6] = [
    "refactor",
    "cleanup",
    "clean up",
    "internal",
    "implementation detail",
    "under the hood",
];

/// File-name-extension markers that indicate a line names a source path
/// instead of describing user-visible behaviour.
const PATH_EXTENSIONS: [&str; 8] = [
    ".rs", ".toml", ".md", ".py", ".ps1", ".json", ".tex", ".csv",
];

/// Directory-name markers that indicate a line names a repo path even
/// without one of the extensions above immediately following.
const PATH_DIR_MARKERS: [&str; 4] = ["crates/", "tools/", "docs/", "specs/"];

/// One violation of the fragment grammar. `lint_fragment` collects every
/// issue it finds in a single pass rather than stopping at the first, so a
/// contributor sees the whole list at once.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LintIssue {
    /// No line anywhere in the fragment matches one of the four headers.
    NoHeader,
    /// A header line exists, but not as the file's first line -- content
    /// (or a blank line) precedes it.
    HeaderNotFirst,
    /// A second header line appears after the first. A fragment names
    /// exactly one release-notes section; silently keeping "the last one
    /// seen" would hide the mistake instead of failing on it.
    DuplicateHeader { line_no: usize, text: String },
    /// Zero content lines follow the header.
    NoContentLines,
    /// More than three content lines follow the header.
    TooManyContentLines { count: usize },
    /// A blank line interrupts the run of content lines.
    BlankLineAmongContent { line_no: usize },
    /// A content line does not start with the required `- ` bullet marker.
    BadContentLineFormat { line_no: usize, text: String },
    /// A content line contains a developer-voice tell.
    DeveloperVoiceTell {
        line_no: usize,
        tell: &'static str,
        text: String,
    },
    /// A content line names a source-tree path instead of user-visible
    /// behaviour.
    FilePathMention {
        line_no: usize,
        token: String,
        text: String,
    },
}

impl fmt::Display for LintIssue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LintIssue::NoHeader => write!(
                f,
                "no line matches one of the four headers ({})",
                HEADERS.join(", ")
            ),
            LintIssue::HeaderNotFirst => {
                write!(
                    f,
                    "a header line exists but is not the fragment's first line"
                )
            }
            LintIssue::DuplicateHeader { line_no, text } => write!(
                f,
                "line {line_no}: duplicate header {text:?} -- a fragment names exactly one section"
            ),
            LintIssue::NoContentLines => write!(f, "no content lines follow the header"),
            LintIssue::TooManyContentLines { count } => write!(
                f,
                "{count} content lines follow the header; the limit is three"
            ),
            LintIssue::BlankLineAmongContent { line_no } => {
                write!(
                    f,
                    "line {line_no}: blank line interrupts the content-line run"
                )
            }
            LintIssue::BadContentLineFormat { line_no, text } => write!(
                f,
                "line {line_no}: {text:?} does not start with the required \"- \" bullet marker"
            ),
            LintIssue::DeveloperVoiceTell {
                line_no,
                tell,
                text,
            } => write!(
                f,
                "line {line_no}: developer-voice tell {tell:?} in {text:?}"
            ),
            LintIssue::FilePathMention {
                line_no,
                token,
                text,
            } => write!(f, "line {line_no}: path-shaped token {token:?} in {text:?}"),
        }
    }
}

fn is_header(line: &str) -> bool {
    HEADERS.contains(&line)
}

fn looks_like_path(token: &str) -> bool {
    let lower = token.to_ascii_lowercase();
    if PATH_EXTENSIONS.iter().any(|ext| lower.ends_with(ext)) {
        return true;
    }
    PATH_DIR_MARKERS.iter().any(|marker| lower.contains(marker))
}

/// Lint one fragment's full text. `Ok(())` means every rule passed;
/// otherwise every violation found is returned.
pub fn lint_fragment(text: &str) -> Result<(), Vec<LintIssue>> {
    let lines: Vec<&str> = text.lines().collect();

    let any_header_anywhere = lines.iter().any(|line| is_header(line));
    if lines.is_empty() || !is_header(lines[0]) {
        return if any_header_anywhere {
            Err(vec![LintIssue::HeaderNotFirst])
        } else {
            Err(vec![LintIssue::NoHeader])
        };
    }

    // Content region: everything after the header, minus trailing blanks.
    let mut end = lines.len();
    while end > 1 && lines[end - 1].trim().is_empty() {
        end -= 1;
    }
    let content = &lines[1..end];

    // A second header anywhere in the content region is a duplicate --
    // checked first so it is never masked by a count/format issue on the
    // same line.
    let mut duplicate_headers = Vec::new();
    for (i, line) in content.iter().enumerate() {
        if is_header(line) {
            duplicate_headers.push(LintIssue::DuplicateHeader {
                line_no: i + 2,
                text: (*line).to_string(),
            });
        }
    }
    if !duplicate_headers.is_empty() {
        return Err(duplicate_headers);
    }

    if content.is_empty() {
        return Err(vec![LintIssue::NoContentLines]);
    }

    let mut issues = Vec::new();
    if content.len() > 3 {
        issues.push(LintIssue::TooManyContentLines {
            count: content.len(),
        });
    }

    for (i, line) in content.iter().enumerate() {
        let line_no = i + 2;
        if line.trim().is_empty() {
            issues.push(LintIssue::BlankLineAmongContent { line_no });
            continue;
        }
        if !line.starts_with("- ") {
            issues.push(LintIssue::BadContentLineFormat {
                line_no,
                text: (*line).to_string(),
            });
            continue;
        }
        let lower = line.to_ascii_lowercase();
        for tell in DEVELOPER_VOICE_TELLS {
            if lower.contains(tell) {
                issues.push(LintIssue::DeveloperVoiceTell {
                    line_no,
                    tell,
                    text: (*line).to_string(),
                });
            }
        }
        for token in line.split_whitespace() {
            let trimmed = token.trim_matches(|c: char| "()[],.:;\"'`".contains(c));
            if looks_like_path(trimmed) {
                issues.push(LintIssue::FilePathMention {
                    line_no,
                    token: trimmed.to_string(),
                    text: (*line).to_string(),
                });
            }
        }
    }

    if issues.is_empty() {
        Ok(())
    } else {
        Err(issues)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn accepts_a_well_formed_single_line_fragment() {
        let text = "## Added\n- `verify` now reports the SBOM path in its summary (REL-REQ-3)\n";
        assert_eq!(lint_fragment(text), Ok(()));
    }

    #[test]
    fn accepts_all_four_headers() {
        for header in HEADERS {
            let text = format!("{header}\n- a user-voiced line describing behaviour\n");
            assert_eq!(
                lint_fragment(&text),
                Ok(()),
                "header {header:?} should be accepted"
            );
        }
    }

    #[test]
    fn accepts_three_content_lines_with_trailing_blank_line() {
        let text = "## Fixed\n- first line\n- second line\n- third line\n\n";
        assert_eq!(lint_fragment(text), Ok(()));
    }

    #[test]
    fn rejects_missing_header_entirely() {
        let text = "- a bullet with no header above it\n";
        assert_eq!(lint_fragment(text), Err(vec![LintIssue::NoHeader]));
    }

    #[test]
    fn rejects_unrecognized_header_spelling() {
        // "### Added" (three hashes) and "## added" (wrong case) are both
        // outside the exact four permitted strings.
        for bad in ["### Added", "## added", "## Feature", "Added"] {
            let text = format!("{bad}\n- a line\n");
            assert_eq!(
                lint_fragment(&text),
                Err(vec![LintIssue::NoHeader]),
                "header spelling {bad:?} should be rejected as NoHeader"
            );
        }
    }

    /// ORDER/STRUCTURE: a header that exists but is not the *first* line
    /// must be reported distinctly from a fragment with no header at all --
    /// presence alone is not the check.
    #[test]
    fn rejects_header_that_is_not_the_first_line() {
        let text = "- a bullet before the header\n## Added\n- a line\n";
        assert_eq!(lint_fragment(text), Err(vec![LintIssue::HeaderNotFirst]));
    }

    #[test]
    fn rejects_leading_blank_line_before_header() {
        let text = "\n## Added\n- a line\n";
        assert_eq!(lint_fragment(text), Err(vec![LintIssue::HeaderNotFirst]));
    }

    /// OVERWRITE analogue: a second header must fail loudly, not be
    /// silently accepted as "the last one wins" the way an unguarded
    /// `header = Some(new)` assignment would.
    #[test]
    fn rejects_a_second_header_as_duplicate_not_silently_overwritten() {
        let text = "## Added\n- a line\n## Changed\n";
        assert_eq!(
            lint_fragment(text),
            Err(vec![LintIssue::DuplicateHeader {
                line_no: 3,
                text: "## Changed".to_string(),
            }])
        );
    }

    #[test]
    fn rejects_zero_content_lines() {
        let text = "## Added\n";
        assert_eq!(lint_fragment(text), Err(vec![LintIssue::NoContentLines]));
    }

    #[test]
    fn rejects_zero_content_lines_when_only_trailing_blanks_follow() {
        let text = "## Added\n\n\n";
        assert_eq!(lint_fragment(text), Err(vec![LintIssue::NoContentLines]));
    }

    #[test]
    fn rejects_more_than_three_content_lines() {
        let text = "## Added\n- one\n- two\n- three\n- four\n";
        assert_eq!(
            lint_fragment(text),
            Err(vec![LintIssue::TooManyContentLines { count: 4 }])
        );
    }

    /// ORDER/STRUCTURE: a blank line *between* content lines is a distinct
    /// failure from a blank line only at the end (which is tolerated).
    #[test]
    fn rejects_interior_blank_line_among_content() {
        let text = "## Added\n- one\n\n- two\n";
        assert_eq!(
            lint_fragment(text),
            Err(vec![LintIssue::BlankLineAmongContent { line_no: 3 }])
        );
    }

    #[test]
    fn rejects_content_line_missing_bullet_marker() {
        let text = "## Added\nsomething described without a leading dash\n";
        assert_eq!(
            lint_fragment(text),
            Err(vec![LintIssue::BadContentLineFormat {
                line_no: 2,
                text: "something described without a leading dash".to_string(),
            }])
        );
    }

    #[test]
    fn rejects_developer_voice_tell_refactor() {
        let text = "## Changed\n- refactored the internal loader for clarity\n";
        let result = lint_fragment(text);
        let issues = result.expect_err("developer-voice tells must be rejected");
        assert!(
            issues.iter().any(|i| match i {
                LintIssue::DeveloperVoiceTell { tell, .. } => *tell == "refactor",
                _ => false,
            }),
            "expected a refactor tell, got {issues:?}"
        );
    }

    #[test]
    fn rejects_developer_voice_tell_cleanup_case_insensitively() {
        let text = "## Changed\n- CLEANUP of the error path\n";
        let issues = lint_fragment(text).expect_err("cleanup tell must be rejected");
        assert!(issues.iter().any(|i| match i {
            LintIssue::DeveloperVoiceTell { tell, .. } => *tell == "cleanup",
            _ => false,
        }));
    }

    #[test]
    fn rejects_file_path_mention() {
        let text = "## Fixed\n- fixed a bug in crates/xenon-core/src/render.rs\n";
        let issues = lint_fragment(text).expect_err("a file path must be rejected");
        assert!(
            issues.iter().any(|i| matches!(
                i,
                LintIssue::FilePathMention { token, .. } if token.contains("render.rs")
            )),
            "expected a file-path mention, got {issues:?}"
        );
    }

    #[test]
    fn allows_a_requirement_id_in_parentheses_without_flagging_it_as_a_path() {
        let text = "## Security\n- rejects a hostile input that previously panicked (SEC-REQ-2)\n";
        assert_eq!(lint_fragment(text), Ok(()));
    }

    #[test]
    fn reports_every_issue_in_one_pass_not_just_the_first() {
        let text = "## Added\n- one\n- two\n- three\n- four\n";
        let issues = lint_fragment(text).expect_err("four lines exceeds the limit");
        // TooManyContentLines plus nothing else here (all four lines are
        // otherwise well-formed) -- but the point under test is that the
        // Vec, not a single Result, is the return shape multiple
        // independent problems would populate.
        assert_eq!(issues, vec![LintIssue::TooManyContentLines { count: 4 }]);
    }
}
