//! ObjectId derivation (SPEC-01 §5.1, App K B.4 — normative formula).
//!
//! ```text
//! ObjectId = hex( sha256( part_name + "#cNvPr:" + dec(id) )[0..16] )
//! ```
//!
//! 128-bit truncation, rendered as 32 lowercase hex chars on every JSON
//! surface. Shapes use the authored `p:cNvPr@id` (the format already
//! provides identity — B.4: "do not invent a path hash"). Duplicate
//! `cNvPr@id` within one part: the first occurrence keeps the key, later
//! ones append `":dup" + ordinal` (worked example 3). Elements without a
//! `cNvPr` (paragraphs, runs) key off their parent:
//! `parent_object_id + ":p" + para_index + ":r" + run_index` (0-based,
//! document order) — the parent renders in its canonical 32-lowercase-hex
//! form in the hash input (the SPEC-01 §4.2 canonical rendering; recorded
//! as an interpretation note in PROGRESS since B.4 does not spell out the
//! parent's byte form).
//!
//! Ordering is byte order of the 128-bit value, used only for
//! deterministic map iteration, never semantics (field table, SPEC-01
//! §4.2). `Hash` is implemented here and nowhere else in the model
//! (DM-REQ-14: ObjectId is the only hashable identity).

use sha2::{Digest, Sha256};

/// 128-bit derived object identity (SPEC-01 §4.2 field table: `[u8; 16]`,
/// `Copy+Eq+Hash+Ord`, opaque).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ObjectId([u8; 16]);

impl ObjectId {
    /// Hash one derivation key (B.4's single hash step): first 16 bytes of
    /// `sha256(key)`.
    pub fn from_key(key: &str) -> ObjectId {
        let digest = Sha256::digest(key.as_bytes());
        let mut bytes = [0u8; 16];
        bytes.copy_from_slice(&digest[..16]);
        ObjectId(bytes)
    }

    /// The B.4 shape key: `part_name + "#cNvPr:" + dec(id)`.
    pub fn shape_key(part_name: &str, cnvpr_id: u32) -> String {
        format!("{part_name}#cNvPr:{cnvpr_id}")
    }

    /// Derive a shape id from its part name and authored `cNvPr@id`
    /// (worked example 1).
    pub fn derive_shape(part_name: &str, cnvpr_id: u32) -> ObjectId {
        ObjectId::from_key(&ObjectId::shape_key(part_name, cnvpr_id))
    }

    /// Derive the `:dup<ordinal>` id for the (ordinal+1)-th occurrence of a
    /// duplicated `cNvPr@id` (worked example 3; DM-A1 step 4). `ordinal`
    /// is 1-based: the first duplicate takes `:dup1`.
    pub fn derive_shape_dup(part_name: &str, cnvpr_id: u32, dup_ordinal: u32) -> ObjectId {
        ObjectId::from_key(&format!(
            "{}:dup{dup_ordinal}",
            ObjectId::shape_key(part_name, cnvpr_id)
        ))
    }

    /// Derive a child id from this parent and a `:`-prefixed suffix
    /// (§5.1's parent-relative keys). The parent contributes its canonical
    /// 32-lowercase-hex rendering to the hash input.
    pub fn child_key(&self, suffix: &str) -> ObjectId {
        ObjectId::from_key(&format!("{}{suffix}", self.to_hex()))
    }

    /// Run identity: `parent + ":p" + para + ":r" + run` (worked example
    /// 2; 0-based, document order).
    pub fn run_id(&self, para_index: u32, run_index: u32) -> ObjectId {
        self.child_key(&format!(":p{para_index}:r{run_index}"))
    }

    /// Paragraph identity: `parent + ":p" + para_index` (0-based, document
    /// order).
    ///
    /// **Interpretation, flagged honestly**: SPEC-01 §5.1's normative text
    /// gives the combined key form (parent, a `:p` marker, the paragraph
    /// index, a `:r` marker, then the run index) only for a *run* (worked
    /// example 2 is run-only; there is no separate worked example, or
    /// distinct key grammar, for a paragraph considered on its own) — yet
    /// DM-A1's own postcondition ("every lifted object registered") and
    /// its step 5 ("Register (id to arena slot) in `ModelIndex`") both
    /// read as applying to paragraphs too, since a paragraph is lifted as
    /// its own object ([`crate::tree::Paragraph`]), not merely a container
    /// `Run`s are addressed through. This drops the trailing run-index
    /// suffix from the run form — the same parent-relative idiom one level
    /// up, not a new mechanism — since that is the natural "paragraph
    /// alone" case of the identical addressing scheme runs already use. If
    /// a registry-disciplined spec edit ever pins a different paragraph
    /// key form, this method (and every id it has produced) would need to
    /// change; until then this is the most literal minimal extension of
    /// the stated formula, not a guess unrelated to it.
    pub fn paragraph_id(&self, para_index: u32) -> ObjectId {
        self.child_key(&format!(":p{para_index}"))
    }

    /// The canonical rendering: 32 lowercase hex chars (SPEC-01 §4.2).
    pub fn to_hex(&self) -> String {
        const HEX: &[u8; 16] = b"0123456789abcdef";
        let mut out = String::with_capacity(32);
        for &b in &self.0 {
            out.push(HEX[usize::from(b >> 4)] as char);
            out.push(HEX[usize::from(b & 0x0f)] as char);
        }
        out
    }

    /// The raw 128-bit value (byte order = the `Ord` order).
    pub fn as_bytes(&self) -> &[u8; 16] {
        &self.0
    }

    /// Derive an id for a **part-level** entity — a `Slide`, `SlideMaster`,
    /// or `NotesMaster`, one per part, with no `cNvPr` of its own to key
    /// off of.
    ///
    /// **Not SPEC-01 §5.1's own cited formula** — [`Self::derive_shape`]'s
    /// `part_name + "#cNvPr:" + dec(id)` form is scoped to cNvPr-bearing
    /// shapes only (B.4), and a slide/slideMaster/notesMaster *part* has no
    /// `cNvPr` at all to supply the `id` half of that key. `specs/spec01.tex`'s
    /// own "Core model types" section sketches `Slide`/`MasterId`/
    /// `NotesMasterId` as pseudocode type names only — it never defines a
    /// concrete derivation for them, confirmed by grepping every `specNN.tex`
    /// file in this repo for a real struct definition of any of those names
    /// (zero hits). This is therefore a new, reasoned extension this task
    /// introduces, not a formula transcribed from the spec: `part_name +
    /// "#part"`, hashed the same one-step way [`Self::from_key`] hashes
    /// every other derivation key.
    ///
    /// The `"#part"` suffix is a distinct key-namespace from `shape_key`'s
    /// own `"#cNvPr:{id}"` suffix specifically so a part-level entity's id
    /// can never collide with any shape/run/paragraph id derived from the
    /// same part name, no matter what `cNvPr` ids that part happens to
    /// contain — `"{name}#part"` is never equal to `"{name}#cNvPr:{n}"` for
    /// any decimal `n`, so the two hash inputs never coincide.
    #[must_use]
    pub fn derive_part(part_name: &str) -> ObjectId {
        Self::from_key(&format!("{part_name}#part"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `derive_part`'s own `"#part"` key-namespace can never collide with
    /// `derive_shape`'s `"#cNvPr:{id}"` namespace for the same part name,
    /// no matter what `cNvPr` id a shape in that part happens to carry —
    /// checked over a range of small ids, on a real part-name string.
    #[test]
    fn derive_part_never_collides_with_derive_shape_on_same_part_name() {
        let part_name = "ppt/slides/slide1.xml";
        let part_id = ObjectId::derive_part(part_name);
        for cnvpr_id in 0..64u32 {
            let shape_id = ObjectId::derive_shape(part_name, cnvpr_id);
            assert_ne!(
                part_id, shape_id,
                "derive_part(\"{part_name}\") must never equal \
                 derive_shape(\"{part_name}\", {cnvpr_id})"
            );
        }
    }

    /// Deterministic: the same part name always derives the same id.
    #[test]
    fn derive_part_is_deterministic() {
        let part_name = "ppt/slideMasters/slideMaster1.xml";
        assert_eq!(
            ObjectId::derive_part(part_name),
            ObjectId::derive_part(part_name)
        );
    }

    /// Different part names derive different ids.
    #[test]
    fn derive_part_differs_across_part_names() {
        let a = ObjectId::derive_part("ppt/slides/slide1.xml");
        let b = ObjectId::derive_part("ppt/slides/slide2.xml");
        assert_ne!(a, b);
    }
}
