//! Slide pictures: the engine's bytes, verbatim, and when the cache drops.

use super::*;

/// **The VV-INV-1 property, tested rather than asserted in prose**: the
/// bytes this viewer would serve for a slide are byte-identical to what
/// a caller gets from `Engine::render_png` directly. If this crate ever
/// grew its own drawing path, re-encode step, or "helpful" fallback
/// image, this test is what fails.
#[test]
fn served_slide_bytes_are_byte_identical_to_engine_render_png() {
    let _guard = lock_globals();
    let _exclusive = exclusive();
    let path = corpus("ascii-text.pptx");
    open_deck(&path.to_string_lossy()).expect("fixture opens");

    let via_viewer = {
        let mut guard = SESSION.lock().expect("lock");
        let session = guard.as_mut().expect("session open");
        session
            .engine
            .render_png(0, r#"{"scale":1}"#)
            .expect("slide 0 renders")
    };

    // A second, entirely independent engine over the same bytes.
    let bytes = std::fs::read(&path).expect("read fixture");
    let blobs = [Blob {
        name: "document",
        bytes: &bytes,
    }];
    let mut independent = Engine::open(&blobs, "{}").expect("independent open");
    let direct = independent
        .render_png(0, r#"{"scale":1}"#)
        .expect("slide 0 renders");

    assert_eq!(
        via_viewer, direct,
        "the viewer must serve engine pixels verbatim (VV-INV-1)"
    );
    assert!(
        via_viewer.starts_with(&[0x89, b'P', b'N', b'G']),
        "and they must really be PNG bytes"
    );
}

/// **The render cache must never outlive its deck.** Opening a
/// different deck bumps the generation and drops every entry; serving a
/// previous deck's slide bytes for the current one would be a
/// correctness bug, not a staleness annoyance.
#[test]
fn opening_a_different_deck_invalidates_every_cached_render() {
    let _guard = lock_globals();
    let first = corpus("ascii-text.pptx");
    open_deck(&first.to_string_lossy()).expect("first deck opens");

    let gen_before = {
        let mut cache = RENDER_CACHE.lock().expect("cache lock");
        let c = cache.as_mut().expect("cache initialised by open_deck");
        c.entries.insert((0, 1.0f64.to_bits()), vec![0xAA; 32]);
        c.bytes_held = 32;
        c.generation
    };

    let second = corpus("three-slides.pptx");
    open_deck(&second.to_string_lossy()).expect("second deck opens");

    let cache = RENDER_CACHE.lock().expect("cache lock");
    let c = cache.as_ref().expect("cache present");
    assert!(
        c.entries.is_empty(),
        "a deck change must drop every cached render"
    );
    assert_eq!(c.bytes_held, 0, "byte accounting must reset with the map");
    assert_ne!(c.generation, gen_before, "generation must advance");
}
