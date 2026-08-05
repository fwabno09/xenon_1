# Changelog fragments

Per SPEC-18 ("Changelog fragment format"): each PR that changes user-visible
behaviour adds one `changelog/{pr}.md` file here, shaped like:

```
## Added | ## Changed | ## Fixed | ## Security
- a user-voiced line describing the behaviour change (REQ-ID)
- (1 to 3 lines total)
```

Release assembly concatenates these fragments by header, newest first, into
the release notes. `tools/changelog-lint` (`cargo run -p xenon-changelog-lint
--bin changelog-lint`) enforces the shape mechanically -- including
rejecting developer-voice tells ("refactor", "cleanup", ...) and bare
source-file paths, per the spec's own reasoning: release notes are the
most-read prose the project ships, so the format is checked rather than
hoped for.

No fragments exist here yet: this repository has not cut a release, and
this directory is currently empty of fragments by design, not by omission
-- `changelog-lint` treats an empty (or absent) `changelog/` directory as a
normal steady state, not a lint failure.
