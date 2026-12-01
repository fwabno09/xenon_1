//! `xn_verify`/`xn_serialize` racing `xn_cancel`, driven through the real
//! `extern "C"` symbols, proving `E_CANCELLED` end to end through the C ABI
//! -- the gap `tests/cancel.rs`'s own module doc comment names as not yet
//! closed for those two symbols (see that file's own history: `xn_cancel`
//! landed a real per-handle epoch, but at the time neither `Engine::verify`
//! nor `Engine::serialize` had a poll point to observe it). They do now:
//! `Engine::verify` polls once per slide (`xenon_core::verify::
//! verify_package_cancellable`'s `"verify.slide_boundary"` point) and
//! `Engine::serialize` polls once per still-clean container member
//! (`xenon_opc::writer::reserialize_unedited_cancellable`'s poll point),
//! each against a token snapshotted from `Engine::cancel_handle()` at
//! entry -- the exact handle `xn_cancel` bumps for that slot (`xenon_ffi::
//! abi`'s own module doc comment).
//!
//! **Why this needs real concurrency even though the code under test is
//! synchronous.** `xn_verify`/`xn_serialize` run to completion on the
//! calling thread with no callback or yield point this test could hook;
//! the only way to land a cancel strictly *after* the call's token
//! snapshot and *before* its last poll is to have a second, real OS thread
//! racing `xn_cancel` against it while it runs. That makes this file
//! inherently timing-sensitive, addressed two ways rather than pretended
//! away: (1) the fixture below is not one of the tiny `corpus/00_smoke`
//! decks (three slides is fast enough to finish before a freshly spawned
//! thread is even scheduled) but a synthetic multi-thousand-slide `.pptx`
//! built at test-run time, so the call under test has a wide real window
//! to be interrupted in; (2) the cancelling thread does not fire once and
//! hope, it hammers `xn_cancel` in a tight loop for as long as the worker
//! is still running, so landing *some* call inside that window does not
//! depend on guessing a sleep duration. Both tests below are also proven
//! load-bearing by sabotage-then-revert, quoted in this crate's own PR
//! record rather than in a comment here (the sabotage target is
//! `Engine::verify`/`Engine::serialize` themselves, one crate down, not
//! anything in this file).
#![allow(unsafe_code)] // the point of this file: call the C ABI as C does.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::ffi::CString;
use std::fs;
use std::path::PathBuf;

use xenon_ffi::abi::{xn_cancel, xn_close, xn_open, xn_serialize, xn_verify, XnBlob, XnBuf};
use xenon_ffi::buf::xn_free_buf;
use xenon_ffi::registry::XnHandle;

const XN_OK: i32 = 0;
const E_CANCELLED: i32 = 5;

/// How many `p:sldId` entries (and how many `ppt/slides/slideK.xml` +
/// `slideK.xml.rels` member pairs) the synthetic fixture carries. Large
/// enough that `Engine::verify`'s per-slide loop and `Engine::serialize`'s
/// per-member loop each take long enough, real-world, for a concurrently
/// spawned thread to reliably get scheduled and land at least one
/// post-snapshot `xn_cancel` before the call finishes -- see this file's
/// own module doc comment for why a `corpus/00_smoke` fixture (three
/// slides at most) cannot do this job.
const SLIDE_COUNT: usize = 6000;

/// How many races to attempt before giving up. A single attempt can
/// legitimately lose the race (every `xn_cancel` in that attempt's loop
/// landed before the worker's token snapshot, or the worker finished
/// before the loop got scheduled at all) without that being a real
/// regression; retrying with a *fresh* handle (a used-up handle cannot be
/// re-raced) turns "rare loss" into "must eventually observe the property
/// being tested" while still failing for real if `E_CANCELLED` is never
/// once observed in this many tries.
const MAX_ATTEMPTS: u32 = 20;

fn fixture_src_path(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("tools")
        .join("fixture-src")
        .join("00_smoke")
        .join("three-slides")
        .join(rel)
}

fn read_template(rel: &str) -> Vec<u8> {
    fs::read(fixture_src_path(rel)).unwrap_or_else(|e| panic!("read template {rel}: {e}"))
}

struct StoredEntry {
    /// OPC part-name form (no leading `/`), the same convention
    /// `xenon_opc::writer::RawMember::name` documents.
    name: Vec<u8>,
    bytes: Vec<u8>,
}

fn entry(name: &str, bytes: Vec<u8>) -> StoredEntry {
    StoredEntry {
        name: name.as_bytes().to_vec(),
        bytes,
    }
}

/// The standard CRC-32/IEEE-802.3 (zlib/PNG/ZIP) checksum, bit-by-bit --
/// independently reimplemented here rather than pulled in as a dependency,
/// for the identical reason `xenon_opc::writer::crc32_ieee`'s own doc
/// comment gives for its copy: `xenon-ffi` may depend on `xenon-core` only
/// (ARCH-REQ-1, `crates/xenon-core/tests/layer_check.rs`, "including dev-
/// and build-dependency edges"), so this file cannot reach `xenon-opc` --
/// not even as a dev-dependency -- for its own writer. Verified below
/// against the same textbook `"123456789"` -> `0xCBF43926` vector that
/// copy pins, rather than trusted on sight.
fn crc32_ieee(data: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let mask = 0u32.wrapping_sub(crc & 1);
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

#[test]
fn crc32_ieee_matches_the_textbook_vector() {
    assert_eq!(crc32_ieee(b"123456789"), 0xCBF4_3926);
}

/// A from-scratch, STORED-only (method 0, no compression) ZIP/OPC writer.
/// Deliberately NOT `xenon_opc::writer::write_zip` -- see [`crc32_ieee`]'s
/// own doc comment for why this file cannot import it -- but mirrors that
/// function's binary layout field-for-field for the one method this file
/// needs (no compressed-vs-uncompressed distinction: `compressed ==
/// uncompressed` bytes, same 1980-01-01 DOS-epoch timestamp, same "no data
/// descriptor, ASCII names only" flags, same version-needed/version-made-by
/// pins). Every entry name here is pure ASCII, so the general-purpose
/// UTF-8-name flag bit is always 0.
fn write_zip_stored(entries: &[StoredEntry]) -> Vec<u8> {
    const LOCAL_HEADER_SIG: [u8; 4] = [b'P', b'K', 0x03, 0x04];
    const CD_ENTRY_SIG: [u8; 4] = [b'P', b'K', 0x01, 0x02];
    const EOCD_SIG: [u8; 4] = [b'P', b'K', 0x05, 0x06];
    const DOS_TIME_MIDNIGHT: u16 = 0;
    const DOS_DATE_1980_01_01: u16 = 0x0021;
    const VERSION_MADE_BY: u16 = 20;
    const VERSION_NEEDED_STORED: u16 = 10;

    assert!(
        entries.len() < 0xFFFF,
        "this helper does not implement ZIP64; {} entries is too many",
        entries.len()
    );

    let crcs: Vec<u32> = entries.iter().map(|e| crc32_ieee(&e.bytes)).collect();

    let mut out = Vec::new();
    let mut offsets = Vec::with_capacity(entries.len());
    for (e, &crc) in entries.iter().zip(&crcs) {
        assert!(e.name.len() <= u16::MAX as usize, "member name too long");
        offsets.push(u32::try_from(out.len()).expect("fixture bytes must fit in u32"));
        let len = u32::try_from(e.bytes.len()).expect("member bytes must fit in u32");

        out.extend_from_slice(&LOCAL_HEADER_SIG);
        out.extend_from_slice(&VERSION_NEEDED_STORED.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // gp flags
        out.extend_from_slice(&0u16.to_le_bytes()); // method: stored
        out.extend_from_slice(&DOS_TIME_MIDNIGHT.to_le_bytes());
        out.extend_from_slice(&DOS_DATE_1980_01_01.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&len.to_le_bytes()); // compressed size
        out.extend_from_slice(&len.to_le_bytes()); // uncompressed size
        out.extend_from_slice(&(e.name.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // extra field length
        out.extend_from_slice(&e.name);
        out.extend_from_slice(&e.bytes);
    }

    let cd_start = u32::try_from(out.len()).expect("fixture bytes must fit in u32");
    for ((e, &crc), &lho) in entries.iter().zip(&crcs).zip(&offsets) {
        let len = u32::try_from(e.bytes.len()).expect("member bytes must fit in u32");
        out.extend_from_slice(&CD_ENTRY_SIG);
        out.extend_from_slice(&VERSION_MADE_BY.to_le_bytes());
        out.extend_from_slice(&VERSION_NEEDED_STORED.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // gp flags
        out.extend_from_slice(&0u16.to_le_bytes()); // method: stored
        out.extend_from_slice(&DOS_TIME_MIDNIGHT.to_le_bytes());
        out.extend_from_slice(&DOS_DATE_1980_01_01.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&(e.name.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // extra field length
        out.extend_from_slice(&0u16.to_le_bytes()); // file comment length
        out.extend_from_slice(&0u16.to_le_bytes()); // disk number start
        out.extend_from_slice(&0u16.to_le_bytes()); // internal file attributes
        out.extend_from_slice(&0u32.to_le_bytes()); // external file attributes
        out.extend_from_slice(&lho.to_le_bytes());
        out.extend_from_slice(&e.name);
    }
    let cd_size = u32::try_from(out.len()).expect("fixture bytes must fit in u32") - cd_start;

    out.extend_from_slice(&EOCD_SIG);
    out.extend_from_slice(&0u16.to_le_bytes()); // disk number
    out.extend_from_slice(&0u16.to_le_bytes()); // disk with CD start
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes()); // entries, this disk
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes()); // entries, total
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_start.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes()); // archive comment length: none
    out
}

/// Build a synthetic, valid `.pptx` with [`SLIDE_COUNT`] slides: every
/// non-slide part (master/layout/theme/root rels) is the REAL
/// `tools/fixture-src/00_smoke/three-slides` fixture's own bytes, read
/// verbatim off disk (the same sources `tools/build_smoke_fixtures.ps1`
/// zips, unmodified, into the checked-in `corpus/00_smoke/three-slides.pptx`
/// -- that script's own doc comment: "this script only zips the checked-in
/// part sources verbatim"); only `presentation.xml`, its `.rels`, and
/// `[Content_Types].xml` are generated, scaled to [`SLIDE_COUNT`] entries,
/// and every `ppt/slides/slideK.xml` / `slideK.xml.rels` pair is the exact
/// same real single-slide content the three-slide fixture's own
/// `slide1.xml`/`slide2.xml`/`slide3.xml` already prove identical to each
/// other (an empty `p:spTree`, `a:masterClrMapping` override).
fn build_many_slides_pptx() -> Vec<u8> {
    let slide_xml = read_template("ppt/slides/slide1.xml");
    let slide_rels = read_template("ppt/slides/_rels/slide1.xml.rels");
    let root_rels = read_template("_rels/.rels");
    let master_xml = read_template("ppt/slideMasters/slideMaster1.xml");
    let master_rels = read_template("ppt/slideMasters/_rels/slideMaster1.xml.rels");
    let layout_xml = read_template("ppt/slideLayouts/slideLayout1.xml");
    let layout_rels = read_template("ppt/slideLayouts/_rels/slideLayout1.xml.rels");
    let theme_xml = read_template("ppt/theme/theme1.xml");

    let mut content_types = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
         <Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\n\
         <Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\n\
         <Default Extension=\"xml\" ContentType=\"application/xml\"/>\n\
         <Override PartName=\"/ppt/presentation.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml\"/>\n\
         <Override PartName=\"/ppt/slideMasters/slideMaster1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.presentationml.slideMaster+xml\"/>\n\
         <Override PartName=\"/ppt/slideLayouts/slideLayout1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.presentationml.slideLayout+xml\"/>\n\
         <Override PartName=\"/ppt/theme/theme1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.theme+xml\"/>\n",
    );
    for k in 1..=SLIDE_COUNT {
        content_types.push_str(&format!(
            "<Override PartName=\"/ppt/slides/slide{k}.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.presentationml.slide+xml\"/>\n"
        ));
    }
    content_types.push_str("</Types>\n");

    let mut sld_id_lst = String::new();
    let mut pres_rels = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
         <Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\n\
         <Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster\" Target=\"slideMasters/slideMaster1.xml\"/>\n",
    );
    for k in 1..=SLIDE_COUNT {
        let rid = k + 1; // rId2.. (rId1 is the slideMaster relationship above)
        sld_id_lst.push_str(&format!(
            "<p:sldId id=\"{}\" r:id=\"rId{rid}\"/>\n",
            255 + k
        ));
        pres_rels.push_str(&format!(
            "<Relationship Id=\"rId{rid}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide\" Target=\"slides/slide{k}.xml\"/>\n"
        ));
    }
    pres_rels.push_str("</Relationships>\n");

    let presentation_xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
         <p:presentation xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\">\n\
         <p:sldMasterIdLst><p:sldMasterId id=\"2147483648\" r:id=\"rId1\"/></p:sldMasterIdLst>\n\
         <p:sldIdLst>\n{sld_id_lst}</p:sldIdLst>\n\
         <p:sldSz cx=\"12192000\" cy=\"6858000\"/>\n\
         <p:notesSz cx=\"6858000\" cy=\"9144000\"/>\n\
         </p:presentation>\n"
    );

    let mut entries = Vec::with_capacity(9 + 2 * SLIDE_COUNT);
    entries.push(entry("[Content_Types].xml", content_types.into_bytes()));
    entries.push(entry("_rels/.rels", root_rels));
    entries.push(entry("ppt/presentation.xml", presentation_xml.into_bytes()));
    entries.push(entry(
        "ppt/_rels/presentation.xml.rels",
        pres_rels.into_bytes(),
    ));
    entries.push(entry("ppt/slideMasters/slideMaster1.xml", master_xml));
    entries.push(entry(
        "ppt/slideMasters/_rels/slideMaster1.xml.rels",
        master_rels,
    ));
    entries.push(entry("ppt/slideLayouts/slideLayout1.xml", layout_xml));
    entries.push(entry(
        "ppt/slideLayouts/_rels/slideLayout1.xml.rels",
        layout_rels,
    ));
    entries.push(entry("ppt/theme/theme1.xml", theme_xml));
    for k in 1..=SLIDE_COUNT {
        entries.push(entry(
            &format!("ppt/slides/slide{k}.xml"),
            slide_xml.clone(),
        ));
        entries.push(entry(
            &format!("ppt/slides/_rels/slide{k}.xml.rels"),
            slide_rels.clone(),
        ));
    }

    write_zip_stored(&entries)
}

fn open_bytes(bytes: &[u8]) -> XnHandle {
    let name = b"document";
    let blob = XnBlob {
        name: name.as_ptr().cast::<core::ffi::c_char>(),
        name_len: name.len(),
        bytes: bytes.as_ptr(),
        len: bytes.len(),
    };
    let opts = CString::new("{}").unwrap();
    let mut handle: XnHandle = 0;
    let rc = unsafe { xn_open(&blob, 1, opts.as_ptr(), &mut handle) };
    assert_eq!(rc, XN_OK, "xn_open must succeed on the synthetic fixture");
    handle
}

fn poisoned_out_buf() -> XnBuf {
    XnBuf {
        ptr: 0xDEAD_BEEF_usize as *mut u8,
        len: 999,
        cap: 999,
    }
}

/// One race attempt for `xn_verify`: open a fresh handle onto `bytes`,
/// spawn a worker thread that calls `xn_verify` on it, and hammer
/// `xn_cancel` against the SAME handle from this thread for as long as the
/// worker is still running. Returns the worker's own return code and how
/// many `xn_cancel` calls this thread issued while racing it (every one of
/// which must be `XN_OK` -- App L C.6.8's "valid in every state except
/// CLOSED", proven already by `tests/cancel.rs`; asserted again here as a
/// cheap sanity check, not the property this file exists to add).
fn race_xn_verify_once(bytes: &[u8]) -> i32 {
    let h = open_bytes(bytes);
    let opts = CString::new("{}").unwrap();

    let worker = std::thread::spawn(move || {
        let mut out = poisoned_out_buf();
        let rc = unsafe { xn_verify(h, opts.as_ptr(), &mut out) };
        if rc == XN_OK {
            unsafe { xn_free_buf(out) };
        }
        rc
    });

    // A short sleep between polls, not a bare spin -- the same reasoning
    // `tests/cancel.rs`'s own busy-slot test gives for its identical
    // choice: this loop's job is to overlap the worker often enough to
    // land a post-snapshot cancel, not to win a CPU race against it, and
    // an unyielding spin here can starve the worker thread of real
    // progress on a contended machine.
    let mut cancel_calls: u64 = 0;
    while !worker.is_finished() {
        assert_eq!(
            xn_cancel(h),
            XN_OK,
            "xn_cancel must always be XN_OK against a live handle"
        );
        cancel_calls += 1;
        std::thread::sleep(std::time::Duration::from_micros(20));
    }

    let rc = worker.join().expect("xn_verify worker must not panic");
    assert!(
        cancel_calls > 0,
        "the racing loop must have issued at least one xn_cancel call \
         while xn_verify was in flight"
    );

    assert_eq!(xn_close(h), XN_OK);
    rc
}

/// SPEC-07 API-REQ-24 / App L C.6.4: `xn_verify` can return `E_CANCELLED`
/// when a poll point observes the shared epoch move. Retries up to
/// [`MAX_ATTEMPTS`] times (see that constant's own doc comment) and fails
/// only if `E_CANCELLED` is never once observed.
///
/// **Proven load-bearing by sabotage-then-revert** (commenting out
/// `Engine::verify`'s `token.check`-driven call, i.e. reverting it to call
/// the plain, non-cancellable `crate::verify::verify_package`): this test
/// then fails for real, every one of [`MAX_ATTEMPTS`] attempts reporting
/// `XN_OK` instead of `E_CANCELLED` -- observed output quoted in this
/// crate's own change record. Reverted; green again.
#[test]
fn xn_verify_can_observe_a_concurrent_xn_cancel_and_returns_e_cancelled() {
    let bytes = build_many_slides_pptx();

    let mut last_rc = XN_OK;
    for attempt in 1..=MAX_ATTEMPTS {
        last_rc = race_xn_verify_once(&bytes);
        if last_rc == E_CANCELLED {
            return;
        }
        eprintln!(
            "xn_verify race attempt {attempt}/{MAX_ATTEMPTS}: rc={last_rc} \
             (XN_OK means the race was lost this time -- retrying)"
        );
    }
    panic!(
        "xn_verify never returned E_CANCELLED (5) in {MAX_ATTEMPTS} racing \
         attempts against a {SLIDE_COUNT}-slide fixture; last rc was {last_rc}"
    );
}

/// One race attempt for `xn_serialize`, structurally identical to
/// [`race_xn_verify_once`] but over the two-`XnBuf*` serialize surface: on
/// `XN_OK` both out-buffers must be freed, and the App L C.6.7 "both or
/// neither" contract is checked directly (a bug that filled one buffer and
/// left the other empty would be a second, independent defect this race
/// test would also catch).
fn race_xn_serialize_once(bytes: &[u8]) -> i32 {
    let h = open_bytes(bytes);

    let worker = std::thread::spawn(move || {
        let mut out_pptx = poisoned_out_buf();
        let mut out_loss = poisoned_out_buf();
        let rc = unsafe { xn_serialize(h, &mut out_pptx, &mut out_loss) };
        if rc == XN_OK {
            unsafe {
                xn_free_buf(out_pptx);
                xn_free_buf(out_loss);
            }
        } else {
            assert_eq!(
                out_pptx.len, 0,
                "a failed xn_serialize must leave out_pptx zeroed (App L C.6.7 both-or-neither)"
            );
            assert_eq!(
                out_loss.len, 0,
                "a failed xn_serialize must leave out_loss_json zeroed (App L C.6.7 both-or-neither)"
            );
        }
        rc
    });

    // See `race_xn_verify_once`'s identical comment for why this sleeps
    // rather than spins.
    let mut cancel_calls: u64 = 0;
    while !worker.is_finished() {
        assert_eq!(
            xn_cancel(h),
            XN_OK,
            "xn_cancel must always be XN_OK against a live handle"
        );
        cancel_calls += 1;
        std::thread::sleep(std::time::Duration::from_micros(20));
    }

    let rc = worker.join().expect("xn_serialize worker must not panic");
    assert!(
        cancel_calls > 0,
        "the racing loop must have issued at least one xn_cancel call \
         while xn_serialize was in flight"
    );

    assert_eq!(xn_close(h), XN_OK);
    rc
}

/// SPEC-07 API-REQ-24 / App L C.6.7: `xn_serialize` can return
/// `E_CANCELLED` when its per-member poll point observes the shared epoch
/// move. Same retry posture as the `xn_verify` test above, for the same
/// reason.
///
/// **Proven load-bearing by sabotage-then-revert** (commenting out the
/// `token.check` arm inside `Engine::serialize`'s `poll` closure, i.e.
/// making the closure unconditionally return `true` so
/// `reserialize_unedited_cancellable` never sees a cancel): this test then
/// fails for real, every one of [`MAX_ATTEMPTS`] attempts reporting `XN_OK`
/// instead of `E_CANCELLED` -- observed output quoted in this crate's own
/// change record. Reverted; green again.
#[test]
fn xn_serialize_can_observe_a_concurrent_xn_cancel_and_returns_e_cancelled() {
    let bytes = build_many_slides_pptx();

    let mut last_rc = XN_OK;
    for attempt in 1..=MAX_ATTEMPTS {
        last_rc = race_xn_serialize_once(&bytes);
        if last_rc == E_CANCELLED {
            return;
        }
        eprintln!(
            "xn_serialize race attempt {attempt}/{MAX_ATTEMPTS}: rc={last_rc} \
             (XN_OK means the race was lost this time -- retrying)"
        );
    }
    panic!(
        "xn_serialize never returned E_CANCELLED (5) in {MAX_ATTEMPTS} racing \
         attempts against a {SLIDE_COUNT}-slide fixture; last rc was {last_rc}"
    );
}

/// A control alongside the two race tests above: with no concurrent
/// `xn_cancel` at all, `xn_verify` on the same large synthetic fixture
/// must succeed normally and see all [`SLIDE_COUNT`] slides. This is what
/// pins the fixture itself as valid (so a race test failure above means
/// the cancellation wiring is broken, not that the synthetic `.pptx` this
/// file builds by hand is malformed) and proves large-N alone is not what
/// produces `E_CANCELLED`.
#[test]
fn xn_verify_succeeds_normally_on_the_large_fixture_with_no_cancel() {
    let bytes = build_many_slides_pptx();
    let h = open_bytes(&bytes);
    let opts = CString::new("{}").unwrap();
    let mut out = poisoned_out_buf();
    let rc = unsafe { xn_verify(h, opts.as_ptr(), &mut out) };
    assert_eq!(
        rc, XN_OK,
        "xn_verify without a concurrent cancel must succeed"
    );
    let bytes_out = unsafe { core::slice::from_raw_parts(out.ptr, out.len) };
    let json = core::str::from_utf8(bytes_out)
        .expect("verify report is UTF-8 JSON")
        .to_string();
    unsafe { xn_free_buf(out) };
    assert!(
        json.contains(&format!(r#""slide_count":{SLIDE_COUNT}"#)),
        "the report must see all {SLIDE_COUNT} synthetic slides: {json}"
    );
    assert_eq!(xn_close(h), XN_OK);
}

/// The `xn_serialize` half of the control above: no concurrent cancel,
/// same large fixture, must succeed and hand back real bytes.
#[test]
fn xn_serialize_succeeds_normally_on_the_large_fixture_with_no_cancel() {
    let bytes = build_many_slides_pptx();
    let h = open_bytes(&bytes);
    let mut out_pptx = poisoned_out_buf();
    let mut out_loss = poisoned_out_buf();
    let rc = unsafe { xn_serialize(h, &mut out_pptx, &mut out_loss) };
    assert_eq!(
        rc, XN_OK,
        "xn_serialize without a concurrent cancel must succeed"
    );
    assert!(out_pptx.len > 0, "serialized bytes must be non-empty");
    assert!(out_loss.len > 0, "loss-summary JSON must be non-empty");
    unsafe {
        xn_free_buf(out_pptx);
        xn_free_buf(out_loss);
    }
    assert_eq!(xn_close(h), XN_OK);
}
