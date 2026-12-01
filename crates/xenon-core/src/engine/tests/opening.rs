//! Opening: what `Engine::open` accepts and what it refuses.

use super::*;

/// Real end-to-end proof: a real three-slide `.pptx` from
/// `corpus/00_smoke/` opens through `Engine::open` and reports the
/// correct slide count through the real presentation-order path (not
/// the lexicographic fallback — this fixture's own `p:sldIdLst`
/// resolves).
#[test]
fn engine_open_real_three_slide_fixture_reports_three_slides() {
    let bytes = fs::read(corpus_path("three-slides.pptx")).expect("read fixture");
    let blobs = [Blob {
        name: "document",
        bytes: &bytes,
    }];
    let engine = Engine::open(&blobs, "{}").expect("open real fixture");
    assert_eq!(engine.slide_count(), 3);
}

/// Same real-file proof for the one-slide fixture — guards against a
/// mapping that happens to be right only for the three-slide case
/// (e.g. an off-by-one that a single always-3 stub would hide).
#[test]
fn engine_open_real_one_title_fixture_reports_one_slide() {
    let bytes = fs::read(corpus_path("one-title.pptx")).expect("read fixture");
    let blobs = [Blob {
        name: "document",
        bytes: &bytes,
    }];
    let engine = Engine::open(&blobs, "{}").expect("open real fixture");
    assert_eq!(engine.slide_count(), 1);
}

#[test]
fn engine_open_rejects_empty_blob_list() {
    let err = Engine::open(&[], "{}").expect_err("empty blobs must be rejected");
    assert_eq!(err.code(), 1);
    assert_eq!(err.name(), "E_INVALID_ARG");
}

#[test]
fn engine_open_rejects_wrong_first_blob_name() {
    let bytes = fs::read(corpus_path("minimal.pptx")).expect("read fixture");
    let blobs = [Blob {
        name: "not_document",
        bytes: &bytes,
    }];
    let err = Engine::open(&blobs, "{}").expect_err("wrong blobs[0] name must be rejected");
    assert_eq!(err.code(), 1);
    assert_eq!(err.name(), "E_INVALID_ARG");
}

#[test]
fn engine_open_rejects_zero_length_document_blob() {
    let blobs = [Blob {
        name: "document",
        bytes: &[],
    }];
    let err = Engine::open(&blobs, "{}").expect_err("zero-length document must be rejected");
    assert_eq!(err.code(), 1);
    assert_eq!(err.name(), "E_INVALID_ARG");
}

#[test]
fn engine_open_rejects_duplicate_attachment_names() {
    let bytes = fs::read(corpus_path("minimal.pptx")).expect("read fixture");
    let blobs = [
        Blob {
            name: "document",
            bytes: &bytes,
        },
        Blob {
            name: "document",
            bytes: &bytes,
        },
    ];
    let err = Engine::open(&blobs, "{}").expect_err("duplicate names must be rejected");
    assert_eq!(err.code(), 1);
    assert_eq!(err.name(), "E_INVALID_ARG");
}

/// SPEC-07's own edge-case list: "encrypted CFB (`E_ENCRYPTED` before
/// OPC parsing)". Only the eight-byte CFB signature is real (the
/// detection itself is signature-only, `xenon_opc::container::
/// read_inventory`'s own first check — see that function's doc
/// comment) — this is a real call through `Engine::open`, not a unit
/// test of the mapping function in isolation.
#[test]
fn engine_open_maps_cfb_signature_to_encrypted() {
    let mut bytes = vec![0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
    bytes.extend(std::iter::repeat_n(0u8, 504));
    let blobs = [Blob {
        name: "document",
        bytes: &bytes,
    }];
    let err = Engine::open(&blobs, "{}").expect_err("CFB signature must be rejected");
    assert_eq!(err.code(), 13);
    assert_eq!(err.name(), "E_ENCRYPTED");
}

/// Garbage, non-ZIP bytes map to `E_NOT_OPC`, real call through
/// `Engine::open`.
#[test]
fn engine_open_maps_garbage_bytes_to_not_opc() {
    let bytes = b"this is not a zip file at all, just text".to_vec();
    let blobs = [Blob {
        name: "document",
        bytes: &bytes,
    }];
    let err = Engine::open(&blobs, "{}").expect_err("garbage bytes must be rejected");
    assert_eq!(err.code(), 2);
    assert_eq!(err.name(), "E_NOT_OPC");
}
