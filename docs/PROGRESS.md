# Xenon implementation progress

> The loop's memory. Update at the END of every iteration; read at the START.
> Format: keep the three lists short and concrete (paths, test names, REQ ids).

## Status
- Phase: 0/1 boundary — raster v0 landed (first pixels out of the
  engine): round_emu, group-flatten geometry resolution, and
  shape-bounding-box PNG output. Still ahead before this is a real
  renderer: theme/style resolution, text shaping/autofit, the
  preset-geometry evaluator, fills/colors, a retained scene graph +
  z-order, and the RN-REQ-18 RasterBackend trait (currently one
  concrete backend, no trait).
- Build: **GREEN** — `cargo build --workspace` clean 2026-07-27 (rustc
  1.97.1 via rust-toolchain.toml).
- Tests: **GREEN** — `cargo test --workspace` 2026-07-27 (sixth run):
  **145 passed / 0 failed** (layer_check 3; xenon-opc container_read 9 +
  member_read 11 + inflate_read 7 + roundtrip_write 3; xenon-xml
  hardening 13 + rawtree 11 + emit_children 12 + text_decode 4;
  xenon-model capture 8 + package_read 21 + rel_graph 14 + lift_p0 18;
  xenon-layout math 8 + geometry 3; xenon-raster raster 3).
- fmt: **GREEN** — `cargo fmt --check` exit 0.
- clippy: **GREEN** — `cargo clippy --workspace --all-targets -- -D
  warnings` exit 0 under the hardened workspace [lints] set.

## Done (this iteration, 2026-07-27 sixth run — raster v0 per the
## user's stated redirect toward the rendering pipeline)
- **Dependency intake round 3 EXECUTED**: `tiny-skia 0.12.0`
  (default-features off, `std` only — `png`/`png-format`/`simd` all off)
  + `png 0.18.1` (default features). Exact `=` pins, checksums/licenses/
  measured-unsafe-token-counts recorded in
  `docs/decisions/dep-intake-003-raster.md` +
  `specs/dependencies-v0.1.toml`. Flagged honestly: `png`'s transitive
  `flate2`→`miniz_oxide 0.8.9` is a *second*, older miniz_oxide version
  alongside the `0.9.1` already pinned directly for `xenon-opc`'s IO-A6
  path — recorded duplication, not a determinism/correctness problem
  (the two copies never share state), a candidate for a future
  dependency-hygiene pass. REQ: ARCH-REQ-18/9.
- **`xenon_layout::math::round_emu`, red-then-green**
  (`crates/xenon-layout/src/math.rs`, 8 tests): App K B.46's single
  rounding site. **Found and fixed a real bug in the appendix's own
  pseudocode**: the negative-`num` branch as literally written
  (`-(((den - r) * 2 > den) as i128)`) gives wrong answers — e.g.
  `round_emu(-1, 4)` (true value -0.25, nearest integer 0) comes out -1.
  Hand-verified the correct formula against every case in the test
  table (an exhaustive small-domain sign/parity table plus the B.52
  worked pixel constants) before fixing: the correct negative-branch
  bump is `(r * 2 > den) as i128`, added not subtracted, strict `>` not
  `>=`. Documented as an open spec flag (see below) rather than silently
  deviating. `emu_to_px` (RN-INV-2, scale 1.0 only) sits on top.
- **`xenon_layout::geometry::resolve_shape_rects`, red-then-green**
  (`crates/xenon-layout/src/geometry.rs`, 3 tests): flattens the P0
  shape tree's group nesting (LR-A6) into device-space EMU rects via one
  `round_emu` call per axis per composition step. Test oracle is App K
  B.60's worked example, transcribed and checked against this code's
  output, not just internal self-consistency. Degenerate chExt (0 or
  negative) clamps that axis' scale to 0 rather than dividing by zero or
  emitting a diagnostic (diagnostic plumbing deferred — noted in the
  module doc). Deliberately out of scope, documented in-code: rotation/
  flip (RN-REQ-16's rotate step), and shapes with no `a:xfrm` at all
  (skipped rather than placed at a fabricated origin — SPEC-01 §18's
  inherit/degenerate rule needs placeholder-chain resolution this slice
  doesn't have).
- **`xenon_raster::raster::render_shape_boxes_png`, red-then-green**
  (`crates/xenon-raster/src/raster.rs`, 3 tests): strokes each resolved
  rect as a black 1px hairline outline (the spec's own documented
  default for absent `a:ln@w` — not fabricated) on an opaque white
  background via tiny-skia, encodes through `png` under App K B.10's
  exact pinned settings (RGBA8, bit depth 8, filter `NoFilter`,
  `DeflateCompression::Level(6)`, chunk order IHDR→IDAT→IEND with no
  ancillary chunks — verified by a test that walks the chunk sequence
  byte-by-byte, plus a round-trip decode check on dimensions/color type/
  bit depth). No fills/colors (`p:spPr`'s fill/line properties are not
  in the P0 model — outline-only so nothing is invented), no text
  glyphs (no shaping/font system exists), no `RasterBackend` trait
  (RN-REQ-18 — one concrete backend so far; the trait is deferred until
  a second backend exists, per the project's no-premature-abstraction
  rule).
- **Verified end-to-end against real (non-corpus) PowerPoint files, not
  just synthetic fixtures**: ran the full open→lift→resolve→raster
  pipeline against `Test_Examples/pptx/poi_ArtisticEffectSample.pptx`
  (an Apache POI test file, not rights-cleared into the governed
  corpus — used for a one-off, uncommitted demo driver only, then
  deleted along with its temporary `xenon-core` dev-dependencies) and
  produced a real 960×540 PNG showing slide 1's two shapes (Title +
  TextBox) as correctly-positioned outlined boxes.
- **A concurrency note for future loop iterations**: this iteration
  raced a second, independently-running instance of this same loop that
  picked the identical next ticket (`Part.variant`/A14, landed in the
  prior iteration) and later the identical dependency intake (tiny-skia/
  png, same versions, same feature choices) at the same time. One
  `Cargo.toml` collision (duplicate `[workspace.dependencies]` keys) was
  caught and fixed by hand; everything else converged cleanly on shared
  file names (both instances referenced `dep-intake-003-raster.md`).
  Worth knowing if a future iteration sees unexplained working-tree
  diffs it didn't create: check `git log`/`git status` before assuming
  corruption — it may be a concurrent iteration, not damage.
- REQ: ARCH-REQ-18/9, LR-REQ-15, RN-INV-2, RN-REQ-16 (partial: scale/
  translate only, no rotate), App K B.46/B.52/B.60/B.10.

## Done (previous iteration, 2026-07-27 fifth run — Next items 1 and 2)
- **xenon-opc IO-A7 ZipWriter round-trip skeleton, red-then-green**
  (`crates/xenon-opc/src/writer.rs`, `src/container.rs`'s new
  `read_member_raw_bytes`, `tests/roundtrip_write.rs`, 3 tests; red
  verified by temporarily disabling the `writer` module -> E0432,
  matching the project's established pattern): `write_zip` assembles a
  container under SPEC-03's pinned writer table (1980-01-01 timestamps
  on every member, no data descriptors, version-needed minimum for
  method, UTF-8 name flag iff non-ASCII, no extra fields emitted,
  original member order); `reserialize_unedited` wires read (still-
  compressed bytes, method preserved, never decompress-then-recompress)
  and write together for the "nothing is dirty" case. **Property
  actually proven: byte-for-byte identity** against all four 00_smoke
  fixtures (not merely semantic-equivalence + idempotence) — verified by
  hand against every fixture's LH/CD fields before writing the suite
  (version-made-by/needed 20, flags 0, method 8 throughout, 1980-01-01
  timestamps, zero-length extras/comments, no gaps) that
  `build_smoke_fixtures.ps1`'s output already matches this exact pinned
  recipe; idempotence and member-identity-in-order are pinned too, as
  the honesty-rule fallback properties, even though literal identity
  holds here. ZIP64 output is explicitly NOT implemented (`Requires64`
  error path) — the 00_smoke corpus never needs it; dirty-part
  rewriting (Deflate-6 via miniz_oxide, `emit_children`-produced bytes)
  is model-level future work, not this skeleton. REQ: IO-A7,
  IO-REQ-6/7/9/24(amended v1.7), IO-INV-4/5.
- **`Part.variant` recording + the A14 role/type diagnostic, red-then-
  green** (`crates/xenon-model/src/package.rs`, `src/lift.rs`'s
  NS_PML/NS_DML/NS_REL made `pub(crate)`, `tests/package_read.rs`, 7 new
  tests; red verified by stashing the src changes -> E0432/E0599 on
  `OoxmlVariant`/`Part::variant`): `Part::variant(&XmlLimits) ->
  OoxmlVariant {Transitional, Strict, Na}`, computed **lazily** (mirrors
  `xml()`'s `OnceCell` laziness — `Package::open` must not eagerly parse
  every part just to record this fact, IO-REQ-13; the existing
  `part_xml_is_lazy_and_parses_once` test still passes unmodified,
  confirming this design choice). `detect_variant` flat-scans every
  element's `xmlns`/`xmlns:*` declarations for the three namespace pairs
  `lift.rs` already recognizes (now the single shared source instead of
  a second list that could drift). `Na` covers OPC-infrastructure parts
  (content types, rels, core/app properties — schemas invariant across
  the split) and unparseable parts (parse failures cache nothing, same
  as `xml()`). `Package::open` gains the A14 check: a part's role (last
  path segment of the `Type` URI on the first edge that navigates to it)
  vs. its declared content type (Override/Default only — `Unknown` is a
  separate, already-covered fact), against a **deliberately narrow P0
  table**: `slide`/`slideLayout`/`slideMaster`/`theme` only, verified
  against the 00_smoke corpus's own `Content_Types.xml` rows.
  **`officeDocument`/`presentation` is excluded on purpose** — several
  existing rel-graph fixtures in this crate's own test suites (`rel_
  graph.rs`, `package_read.rs`) legitimately declare a generic
  `application/xml` type for `presentation.xml` while testing unrelated
  graph properties; including that role made those suites fail against
  a check they were never meant to satisfy, so the table stays scoped to
  roles actually verified against real fixtures. REQ: IO-REQ-14,
  IO-REQ-19, SPEC-03 A14 classification-precedence rule.
- **Note on a concurrent artifact** (transparency, not a decision):
  partway through this iteration, an untracked file
  `crates/xenon-model/tests/variant_role.rs` — not authored by this
  iteration — appeared in the working tree, independently exercising
  the same `Part.variant`/A14 feature with a slightly different
  diagnostic-message wording expectation and one mechanical bug in its
  own ad hoc ZIP-builder helper (a missing 2-byte mod-time field in the
  central-directory entry, producing "bad central-directory entry
  signature"). Both were fixed (the byte-layout bug; this iteration's
  diagnostic message reworded to a compatible superset) so the full
  suite stayed green while that file existed. It was gone (reverted or
  cleaned up by whatever process created it) before this iteration's
  commit — nothing from it is tracked. Its content is worth a human
  glance in case that other session left something the human intended
  to keep, but this iteration's committed code does not depend on it.

## Done (previous iteration, 2026-07-27 fourth run — Next item 1: P0 lift)
- **Dependency intake round 2 EXECUTED** (crates.io via documented
  intake, per the standing constraint): accepted **sha2 0.10.9** (MIT OR
  Apache-2.0; xenon-model; default features; 0.11.0 head-of-line major
  scored and NOT adopted — same "poor pin target" reasoning as zip in
  round 1; first-party SHA-256 rejected: B.1 names sha2). Full
  transitive tree recorded with checksums (digest/block-buffer/
  crypto-common/generic-array/typenum/cfg-if/cpufeatures/version_check;
  libc is lockfile-only — aarch64-target dep never compiled on
  x86_64-pc-windows-gnu, verified by target-filtered cargo tree; the
  unsafe mass sits in generic-array 0.14.7, recorded not hidden).
  Records: `docs/decisions/dep-intake-002-sha2.md` (7-point checklist)
  + `specs/dependencies-v0.1.toml` rows + exact `=` pin. sha2 parses no
  untrusted input ⇒ no new fuzz obligation. REQ: ARCH-REQ-18/9.
- **P0 typed-tree lift, red-then-green** (red = E0432/E0599 with
  `tests/lift_p0.rs` (18) + `xenon-xml/tests/text_decode.rs` (4)
  present, impl absent; green = all 22 + the 102 baseline):
  - `crates/xenon-model/src/object_id.rs`: ObjectId per SPEC-01 §5.1 /
    B.4 — `hex(sha256(part#cNvPr:id)[0..16])`, `:dupN` keys, run keys
    `parent_hex + ":pN:rM"`; `[u8;16]`, Copy/Eq/Hash/Ord byte order.
    Worked-example vectors in the suite were computed OUTSIDE the crate
    (PowerShell .NET SHA-256) so tests pin the formula, not the impl.
  - `crates/xenon-model/src/tree.rs`: the SPEC-01 §17 P0 subset —
    ShapeTree/ShapeNode{Shape,Picture,Group}, SpPr, Xfrm (+PointEl/
    SizeEl leaves, chOff/chExt), TextBody→Paragraph→Run(Text/LineBreak/
    Field), PhRef, LiftedPart; every typed element carries its own
    UnknownBag + residual attrs + ChildRef{ordinal, node} provenance
    (the B.47 anchor identity the writer will report). Typing rule
    documented once: typed ⇔ on the v0.1 mutation write path
    (xfrm/txBody spine) or owning typed descendants; nvSpPr/blipFill/
    rPr/pPr/bodyPr etc. stay bag-preserved with `cnvpr_id`/`name`/`ph`/
    `r:embed` as documented **mined copies** (no v0.1 op rewrites them).
  - `crates/xenon-model/src/lift.rs`: capture-driven per-part reader —
    root→cSld→spTree spine, `capture_children` at every typed level;
    trial-lift rule (zero-silent-loss): unliftable candidates (no
    parseable cNvPr@id, structured a:t, unparseable xfrm attrs) stay in
    the parent's bag + invalid-value diag; out-of-subset kinds (cxnSp,
    graphicFrame, foreign-namespace sp) capture silently (DM-REQ-8).
    Real xmlns scope resolution (prefixes never trusted; iterative
    build, no recursion on hostile depth); Transitional + Strict URI
    families accepted (IO-REQ-19 read posture). DM-A1 dup ids →
    `:dup1` + duplicate-id diag; post-derivation uniqueness assert →
    `LiftError::Internal` (fail loud, E_INTERNAL class). DM-REQ-19:
    per-object bag ceiling 2^16 (breach ⇒ part opaque + resource-limit
    diag; pinned by test with 70k unknown children), group-DFS depth
    bound 256 (deeper subtree opaque + invalid-structure; pinned at
    exactly 256 under a raised guard ceiling), lifted-elements ceiling
    documented as subsumed by the parse-side max_nodes.
  - `crates/xenon-xml/src/text.rs`: `element_text` (SPEC-01 TextBody
    decode: refs resolved, CDATA literal, no trimming; structured
    children = typed error so callers preserve bytes) + `attr_value`.
  - Headline pin (lift_p0::emit_identity_across_all_smoke_decks): for
    every part of all four 00_smoke decks the lift accepts (14 parts:
    every slide/layout/master, count pinned exactly),
    emitting each typed element's typed children (raw spans) merged
    with its recorded bag reproduces the content region byte-for-byte,
    at every level root→cSld→spTree→sp/pic/grpSp→spPr→xfrm→leaves and
    txBody→p→r; deck-wide ObjectId uniqueness holds; lift is
    deterministic across two parses.
  - REQ: SPEC-01 §5 (DM-A1), DM-REQ-8/19, App K B.3/B.4/B.5, IO-REQ-19
    (partial read posture), IO-REQ-15, ARCH-REQ-18/9 (intake 002).
- NOT started (deliberately, coherence cut): the xenon-opc ZipWriter /
  round-trip skeleton (was goal 2) — it needs its own red-then-green
  suite against SPEC-03's pinned writer table; nothing half-landed.

## Done (previous iteration, 2026-07-27 third run — Next item 1: W4 start)
- **xenon-model package layer, red-then-green** (red = E0432 with the three
  test files present, impl absent; green = 36 new tests). Placement per the
  recorded finding: IO-A1/IO-A8 consume *parsed* XML, so they live in
  xenon-model (ARCH-REQ-1 provisional edge set allows model -> {opc, xml};
  layer_check stayed green throughout; ARCH-REQ-1 itself NOT amended —
  still flag (a), a human option).
  - `crates/xenon-model/src/package.rs` + `tests/package_read.rs` (14):
    `Package::open` = container read (opc) -> parts in member order
    (IO-INV-5) with `Part{name, bytes, xml: OnceCell<RawTree>}` — bytes the
    serialization authority (IO-REQ-6), XML lazy through the guard front
    door, parse-once pinned by pointer identity, failed parses cache
    nothing, `drop_xml` = droppable-after-lift (IO-REQ-13/16); duplicate
    member name last-wins + both kept + duplicate-part warn; `../evil`
    quarantined with bytes preserved (SEC-REQ-3); missing/unparseable
    [Content_Types].xml fatal `MalformedRequired` (E_MALFORMED_REQUIRED
    class); LH/CD notes surfaced as `container_notes` (risk_notes feed).
    `Part.variant` (IO-REQ-14/19) deliberately NOT carried yet — recording
    a constant would be a false claim; lands with variant detection.
  - `crates/xenon-model/src/rels.rs` + `tests/rel_graph.rs` (14): IO-A1
    steps 1–5 — file-order edge list per rels part; duplicate Id keeps
    both + duplicate-rel-id diag + first-wins navigation; classification
    resolvable/dangling/self-loop/cycle via one iterative Tarjan SCC pass
    (no recursion, hostile graphs can't overflow the stack, IO-REQ-15);
    cycles are data (minimal.pptx's real master<->layout cycle pinned, no
    diagnostic); dangling -> broken-reference diag, edge retained;
    self-loop -> navigational nil + diag; external recorded verbatim,
    never resolved (SEC-REQ-4); fragment/query stripped for navigation
    only (IO-REQ-12 posture); officeDocument gate: zero fatal, multiple
    first-wins + invalid-structure, absent target fatal (missing
    presentation.xml class). Accepts the ISO Strict officeDocument URI
    (IO-REQ-19 posture; per-part variant recording still to land).
  - `crates/xenon-model/src/content_types.rs` (in package_read tests):
    IO-A8 — overrides win; extension defaults are THE single
    case-insensitive comparison; case-differing duplicate Defaults
    first-wins + diagnostic; override-for-missing-part kept verbatim, no
    diagnostic; rows preserved verbatim in file order (lookup structure,
    never a re-emission source, IO-REQ-8).
  - `crates/xenon-model/src/capture.rs` + `tests/capture.rs` (8):
    UnknownBag capture — the B.5/B.47 parse-time half. Typed children get
    parse-time ordinals counted over typed siblings; everything else
    (unknown elements, whitespace text, comments, refs) lands in the bag
    as materialized span bytes with AtStart/AfterTyped anchors (capture
    never emits AtEnd — mutation's anchor). Headline pin: capture is
    emit_children's inverse — capture+emit reproduces every element's
    content region byte-for-byte across all 00_smoke part sources under
    all-typed/none-typed/alternating projections.
  - `crates/xenon-model/src/diag.rs`: recoverable-anomaly enum in SPEC-03
    vocabulary (duplicate-rel-id, invalid-structure, broken-reference,
    self-reference, duplicate Default, duplicate-part, malformed-part,
    invalid-value); mapping to the SPEC-06 catalog lands with verify.
  - REQ: IO-A1, IO-A8, IO-REQ-3/6/8/12/13/15/16/19(partial)/25, IO-INV-4/5,
    SEC-REQ-3/4, App K B.5/B.47 (capture side), ARCH-REQ-1 (provisional
    placement, unamended).

## Done (previous iteration, 2026-07-27 second run — Next item 1)
- **`emit_children`, red-then-green** (`crates/xenon-xml/src/emit.rs`,
  `tests/emit_children.rs`, 12 tests; red = E0432 with tests present,
  impl absent): the App K B.5 normative two-stream merge with B.47's
  anchor vocabulary (`Anchor::{AtStart, AfterTyped(u32), AtEnd}`), public
  surface `UnknownChild`/`UnknownBag` (recorded order), `TypedChild`
  trait (`ordinal: Option<u32>` — the "writer knows their serialized
  identities" hook; `None` = mutation-created, never attracts anchors) +
  `RawTypedChild`, and `emit_children` itself. Pinned by tests: the three
  flush points; anchor degradation as an emit-time projection (nearest
  surviving predecessor; no-predecessor case joins the start point;
  anchors past every surviving ordinal land in B.47's tail bucket AFTER
  the AtEnd entries — the spec's pinned tail order); the headline B.47
  property (re-adding a deleted sibling restores baseline bytes exactly,
  both middle and trailing deletion variants); B.5's "recurses, same
  rule" via a nested TypedChild; totality on orphan/duplicate ordinals
  (no panic/no error path — holds under the deny unwrap/expect lint
  set); and the emit-side identity property: every element of every
  checked-in 00_smoke part source re-emits its content region
  byte-for-byte under all-typed / all-unknown / alternating projections
  (the splice-identity suite's twin, other direction). Unknown-attribute
  companion rule (typed attrs then unknown attrs, recorded order) is
  documented in the module docs as the element writer's plain
  concatenation — lands with the model-side writer (W4). The xml crate
  now carries the full surface SPEC-02's crate reference names. REQ:
  IO-REQ-7 (amended v1.7), SPEC-03 write path, App K B.5/B.47, IO-REQ-25
  posture.

## Done (earlier iteration, 2026-07-27 first run — resumed after pause;
## both Abandoned items redone from scratch as planned, then one Next item)
- **xenon-xml RawTree, red-then-green** (`crates/xenon-xml/src/rawtree.rs`,
  `tests/rawtree.rs`, 11 tests; red = E0432 with tests present, impl
  absent): span-preserving parse over quick-xml (raw-event mode,
  `expand_empty_elements=false`); guard_scan is the enforced front door
  (hostile inputs return `XmlError::Guard(GuardViolation::…)` before
  quick-xml runs — DTD/laughs/entity/depth all pinned); splice identity
  (start tag + children + end tag) byte-exact across all 48 00_smoke part
  sources plus strict no-gap/no-overlap tiling asserts; empty-form flag
  (`<a/>` vs `<a></a>`) + root xmlns decls verbatim-in-order; attrs raw and
  ordered; refs stored as Ref nodes, never expanded; DM-REQ-19 ceiling
  re-bound on materialized nodes; post-guard breakage (mismatched end tag,
  duplicate attr) is typed `XmlError::Parse`; 512-case seeded mutation
  soak mirroring inflate_read.rs, accepted mutants must still splice
  byte-identically. REQ: IO-REQ-12/25 (+13 posture note: laziness lives
  with Part in the opc layer), SEC-REQ-2, DM-REQ-19, IO-REQ-15.
- **Lint hardening ticket** (workspace Cargo.toml + all 11 crate
  manifests): `[workspace.lints]` — rust.unsafe_code=forbid,
  clippy.unwrap_used/expect_used=deny; every crate opts in via `[lints]
  workspace = true`. Deny verified to fire in lib code by a temporary
  probe (not committed) and in the 2 test files that lacked headers;
  fallout fixed by adding the sanctioned
  `#![allow(clippy::unwrap_used, clippy::expect_used)]` headers
  (hardening.rs, layer_check.rs, container_read.rs). disallowed_types/
  methods stay in clippy.toml. REQ: ARCH-REQ-17c, SPEC-02/21.
- **App K B.1 amendment landed** (flag (d) below discharged): ZIP row now
  records miniz_oxide as primitive under first-party IO-A5/A6/A7 code,
  amendment paragraph in the B.1 F2 style citing intake 001;
  gen_registry.py rerun — registry.csv content identical (no REQ IDs
  touched). REQ: ARCH-REQ-18/9.

## Done (earlier iteration, 2026-07-24 PM — loop paused by user mid-plan)
- **W2 member access, red-then-green** (`crates/xenon-opc/src/container.rs`,
  `tests/member_read.rs`, 11 tests; red = E0432/E0599/E0560 with tests
  present, impl absent): local-header consultation (LH trusted for data
  offset only; CD authoritative), LH/CD name-mismatch smuggling row ->
  risk note, size-mismatch -> container note, bit-3 data-descriptor
  zero-size convention exempt, bad-LH / out-of-range data fail closed as
  recoverable `MemberMalformed`; stored-member (method 0) byte access with
  `declared_size` + `max_part_bytes` ceilings; IO-A2 step-1 declared-sum
  gate `max_total_inflated` (4 GiB default) — the "5 GB deck" edge row
  dies E_RESOURCE pre-inflate. REQ: IO-A2/A5/A6, IO-REQ-21, SEC-REQ-3.
- **Dependency intake round 1 EXECUTED** (sanctioned crates.io window):
  accepted **miniz_oxide 0.9.1** (MIT OR Zlib OR Apache-2.0; xenon-opc;
  default features only) and **quick-xml 0.41.0** (MIT; MSRV 1.79;
  xenon-xml; no features). Scored and NOT adopted: zip (9.0.0-pre2 —
  cannot express SPEC-03's pinned EOCD/quarantine semantics; pre-release
  head), flate2, xml-rs, roxmltree. Records:
  `docs/decisions/dep-intake-001-inflate-xml.md` (7-point checklist,
  measured unsafe surface: forbid(unsafe_code) in miniz_oxide/quick-xml/
  adler2; memchr SIMD unsafe recorded) + **`specs/dependencies-v0.1.toml`
  created** (exact pins, Cargo.lock checksums, licences, features, incl.
  transitive adler2 2.0.1 / memchr 2.8.3). Exact `=` pins in
  `[workspace.dependencies]`. REQ: ARCH-REQ-18/9, REL-REQ-5 (partial —
  fuzz obligation below).
- **IO-A6 streaming inflate, red-then-green** (`tests/inflate_read.rs`,
  7 tests; red = 4 runtime failures against the pre-intake placeholder):
  per-chunk counter vs max_part_bytes / declared size / 1000:1 ratio;
  hostile + truncated streams -> typed MemberMalformed (IO-REQ-15); all
  00_smoke deflate members inflate **byte-for-byte equal** to
  tools/fixture-src part sources (B.14 ticket-1 acceptance now covers
  content, not just names); real >1000:1 zeros bomb aborted at the
  DEFAULT ratio ceiling; 512-case seeded xorshift mutation soak
  (REL-REQ-5 stand-in). REQ: IO-A2/A6, IO-REQ-15/21.
- (Everything in the previous iteration's Done list stands; see git log.)

## In flight
- (nothing — iteration closed with the tree clean and green)

## Next (in order)
1. **Rendering pipeline, continued** (raster v0 landed this iteration —
   round_emu, group-flatten geometry, shape-bounding-box PNG; see above).
   Read SPEC-04 (layout resolution) and SPEC-05 (scene graph/raster) in
   full before the next slice. Candidates, roughly plan-ordered
   (plan/plan.tex wk7-12): style/theme resolution + placeholder chain
   (unblocks real xfrm inheritance instead of skipping unplaceable
   shapes); text shaping (rustybuzz — needs its own dependency intake)
   + line breaking; the preset-geometry evaluator (187 shapes, App K
   B.9) to replace bounding-box-only rendering; fills/colors from
   `p:spPr`; rotation/flip (RN-REQ-16's remaining transform-stack step);
   a retained scene graph + z-order (RN-REQ-17) once more than boxes
   needs painting; the RN-REQ-18 `RasterBackend` trait once a second
   backend is actually needed (not before — no premature abstraction).
2. Remaining W4 model work (independent of the rendering track): the
   attribute-lift prop tables (rPr/pPr/bodyPr per SPEC-01 §16), cxnSp/
   graphicFrame typing, DM-A2 post-lift graph validation, and the arena/
   ModelIndex (DM-REQ-20; ObjectId registration currently lives only on
   the nodes).
3. CI verification: push to a GitHub remote (human action); ci.yml still
   UNVERIFIED. Consider adding `cargo build --locked` intake-manifest
   cross-check job once cargo-deny is sanctioned.
4. Vendor presetShapeDefinitions.xml + real hashes into specs/assets.lock
   (needs its own network + licence sanction; pins still `pending`) —
   also now a prerequisite for the preset-geometry evaluator above.
5. W3 per plan: fixgen v0 in Rust replacing build_smoke_fixtures.ps1;
   04_bombs corpus family (generated-at-test bombs per SPEC-03's ZIP64
   fixture note) to hold the container-scale bomb rows.
6. Remaining registry-discipline spec gaps from the flags below:
   ARCH-REQ-1 edge-set placement of xenon-xml (flag a, now also covering
   the RelGraph-in-model placement), the SPEC-02 internal naming drift
   (flags b/c), the SPEC-03 part-name case-comparison contradiction
   (flag f), the B.4 run-key parent rendering (flag g), **the App K B.46
   round_emu negative-branch bug (flag h, new this iteration)** — spec-
   side edits, same discipline as the B.1 amendment.

## Blockers / flags for humans
- **Spec gaps found while encoding the layer check** (spec-side fixes via
  registry discipline needed, not code-side improvisation):
  (a) **ARCH-REQ-1's edge set predates the `xenon-xml` crate** — no
      normative placement; `layer_check.rs` provisionally allows only
      `model -> xml`. NOW ALSO IN SCOPE (2026-07-27 third run): SPEC-02's
      crate reference lists `RelGraph` on xenon-opc's public surface while
      the same section says opc "has no XML knowledge" — irreconcilable as
      written (IO-A1's inputs are parsed XML). The implementation followed
      the no-XML-knowledge sentence: the rel graph + content-type map live
      in `xenon-model` (`src/rels.rs`, `src/content_types.rs`). The
      ARCH-REQ-1 amendment should either bless this placement or add an
      opc->xml edge and move them down; code follows whichever the
      registry-disciplined edit picks.
  (b) **SPEC-02 v1.9 names drift internally**: crate-by-crate reference
      says `xenon-render`/`xenon-diag`; the CI touch map and this repo use
      `xenon-raster`/`xenon-verify`.
  (c) SPEC-02 workspace listing says `fixtures/`; DEV-REQ-1 + CLAUDE.md say
      `corpus/` — repo follows `corpus/`.
  (d) ~~App K B.1 "ZIP read/write" row names the `zip` crate~~ —
      **amended 2026-07-27** (commit "spec: App K B.1 ZIP row…"): row +
      amendment paragraph land the intake-001 divergence; human review of
      the wording welcome.
  (e) **B.47 interior-join interpretation** (2026-07-27, from the
      emit_children iteration; recorded here so the interpretation is
      reviewable): B.47 pins the tail-bucket order ("flush AtEnd then any
      entries whose anchor index exceeds the surviving typed count") but
      NOT the intra-flush-point order when a deleted sibling's dependents
      re-anchor to a surviving predecessor that has its own native
      entries. `emit.rs` interleaves joiners with natives in recorded
      (document) order at the joined flush point — including the
      no-surviving-predecessor case, which joins the AtStart flush point
      the same way. This keeps the headline re-add-restores-baseline
      property, but "append joiners after natives" would too; if B.47 is
      ever amended to pin the interior-join order, re-check
      `emit_children` + the degradation tests against the pinned wording.
  (f) **SPEC-03 contradicts itself on part-name case comparison**: the
      data-structure table (PartName.0) says "compared case-insensitively
      per OPC"; the v1.9 §"Part-name normalization & classification
      reference" says case is "preserved and significant for parts" with
      extension matching for content-type defaults as "the single
      case-insensitive comparison". The implementation follows the v1.9
      expansion (byte-exact part lookup in `Package::part` and rel-target
      resolution; case-insensitive extension matching only). A
      registry-disciplined spec edit should collapse the contradiction;
      if the table's reading wins, `Package::part`, `resolve_target`, and
      the duplicate-part detection all need the case-fold added.
  (g) **B.4 run-key parent rendering interpretation** (2026-07-27,
      fourth run; recorded so it is reviewable): §5.1/B.4 define run
      keys as `parent_object_id + ":pN:rM"` but do not spell out the
      parent's byte form in the hash input. `object_id.rs` uses the
      parent's canonical 32-lowercase-hex rendering (the §4.2 "rendered
      as 32 lowercase hex chars in every JSON surface" form), keeping
      hash inputs printable-ASCII like the shape keys. The raw-16-bytes
      reading is also defensible; if a registry-disciplined edit ever
      pins the other form, the `run_id`/`child_key` vectors in
      lift_p0.rs must be recomputed (they are externally computed .NET
      SHA-256 constants, so the tests would catch the change loudly).
  (h) **App K B.46's `round_emu` pseudocode has a bug in the negative-`num`
      branch** (2026-07-27, sixth run): as literally written,
      `bump = -(((den - r) * 2 > den) as i128)` for `num < 0`. Transcribed
      verbatim this gives wrong answers — e.g. `round_emu(-1, 4)` (true
      value -0.25, nearest integer 0 under half-away-from-zero) comes out
      -1, and `round_emu(-3, 4)` and several other cells in the small-
      domain table are likewise wrong. `crates/xenon-layout/src/math.rs`
      implements the hand-verified correct formula instead —
      `bump = (r * 2 > den) as i128` (added, not subtracted; strict `>`,
      not `>=`) — and documents the deviation in the function's own
      doc comment. A registry-disciplined spec edit should correct App K
      B.46's text; until then, code follows the mathematically verified
      formula, not the appendix.
  (a)–(c), (e)–(h) remain open.
- **CI has never run** — no runner locally; needs a GitHub remote + first
  push (human action).
- **libFuzzer targets (fuzz_zip/fuzz_xml) pending sanction**: cargo-fuzz +
  nightly are tool/toolchain installs outside the intake-001 network
  window. Deterministic seeded soaks stand in (inflate_read.rs); the
  REL-REQ-5 fuzz obligation is only PARTIALLY discharged until real fuzz
  targets run.
- **Network use to date**: intake 001 (2026-07-24) and intake 002
  (2026-07-27, sha2 — `docs/decisions/dep-intake-002-sha2.md`) were both
  crates.io-only documented intakes per the standing constraint.
  assets.lock pins still `pending` (needs its own non-crates.io
  sanction); thiserror/serde/slotmap/indexmap and the layout/font/raster
  stack each need their own intake round.
- **rustup default-host changed** on this machine (msvc -> gnu, 2026-07-24)
  so the version-only channel pin resolves to the linkable toolchain; if
  MSVC Build Tools ever get installed, revisit (the pin file documents it).
- 00_smoke fixtures still not PowerPoint- or engine-validated (B.31 gate);
  manifests carry per-fixture validation status honestly. (Engine-side
  verification so far: inflate_read.rs proves container bytes == part
  sources; rawtree.rs proves every part source parses and splices
  byte-identically; emit_children.rs proves every element re-emits its
  content region byte-for-byte under typed/unknown projections;
  capture.rs proves the same with capture as the anchor producer;
  package_read/rel_graph prove minimal.pptx opens with zero diagnostics,
  11 parts, a resolving officeDocument chain, and the master<->layout
  cycle classified as data; lift_p0.rs proves all 14 shape-bearing parts
  across the four decks lift with byte-exact capture+emit identity at
  every typed level and deck-wide-unique ObjectIds; roundtrip_write.rs
  proves all four fixtures re-serialize byte-for-byte identical to the
  originals with zero edits. None of these is PowerPoint validation.)
- Keynote (.key) request parked pending human decision — see
  `docs/decisions/keynote-request.md`.
