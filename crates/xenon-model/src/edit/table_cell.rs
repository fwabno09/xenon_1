//! One table cell rebuilt around new text, in the cell's own look.
//!
//! A cell's text is an `a:txBody`: body properties, a list style, and
//! paragraphs of runs. What the text LOOKS like is said on the runs
//! (`a:rPr`), on the mark that ends each paragraph (`a:endParaRPr`, which
//! is what an empty paragraph is typed in) and on the paragraphs
//! (`a:pPr`). New text is written with the first of each the cell had, so
//! text typed into a cell is the size, colour and alignment the cell's
//! text was -- and a cell emptied keeps them for whatever is typed next.

use super::locate::child_element_named;
use super::table::prefix_of;
use xenon_xml::rawtree::{RawKind, RawTree};
use xenon_xml::text::escape_text;

/// `node`'s bytes under another local name (`a:endParaRPr` as `a:rPr`):
/// the same attributes and children, the same prefix.
fn renamed(tree: &RawTree, node: usize, local: &[u8]) -> Vec<u8> {
    let RawKind::Element {
        name,
        start_tag,
        end_tag,
        ..
    } = &tree.node(node).kind
    else {
        return Vec::new();
    };
    let mut new_name = prefix_of(tree, node);
    new_name.extend_from_slice(local);
    let start = tree.bytes(*start_tag);
    let mut out = Vec::with_capacity(tree.node(node).span.len() + local.len());
    out.push(b'<');
    out.extend_from_slice(&new_name);
    out.extend_from_slice(start.get(1 + name.len()..).unwrap_or_default());
    if let Some(end) = end_tag {
        out.extend_from_slice(&tree.src()[start_tag.end..end.start]);
        out.extend_from_slice(b"</");
        out.extend_from_slice(&new_name);
        out.push(b'>');
    }
    out
}

/// `<{prefix}{local}/>`.
fn empty_element(prefix: &[u8], local: &[u8]) -> Vec<u8> {
    let mut out = b"<".to_vec();
    out.extend_from_slice(prefix);
    out.extend_from_slice(local);
    out.extend_from_slice(b"/>");
    out
}

/// The element that says what text typed into the text body at `body`
/// looks like: its first run's `a:rPr`, or -- for a first paragraph with
/// no run -- that paragraph's `a:endParaRPr`. `None` when neither is
/// there, and the text is plain.
pub(super) fn typed_props_node(tree: &RawTree, body: usize) -> Option<usize> {
    let first = child_element_named(tree, body, b"p")?;
    match child_element_named(tree, first, b"r") {
        Some(run) => child_element_named(tree, run, b"rPr"),
        None => child_element_named(tree, first, b"endParaRPr"),
    }
}

/// What a cell's text is written with: the pieces of its first paragraph
/// that say how text looks.
struct Look {
    /// The first paragraph's `a:pPr`, as written.
    para: Vec<u8>,
    /// The properties of a run, as an `a:rPr`.
    run: Vec<u8>,
    /// The same, as the `a:endParaRPr` that closes a paragraph.
    end: Vec<u8>,
}

impl Look {
    /// The look of the text body at `body` (nothing, for a cell with no
    /// text body or no paragraph).
    fn of(tree: &RawTree, body: Option<usize>) -> Look {
        let para = body
            .and_then(|b| child_element_named(tree, b, b"p"))
            .and_then(|p| child_element_named(tree, p, b"pPr"))
            .map(|n| tree.bytes(tree.node(n).span).to_vec())
            .unwrap_or_default();
        match body.and_then(|b| typed_props_node(tree, b)) {
            Some(node) => Look {
                para,
                run: renamed(tree, node, b"rPr"),
                end: renamed(tree, node, b"endParaRPr"),
            },
            None => Look {
                para,
                run: Vec::new(),
                end: Vec::new(),
            },
        }
    }

    /// One paragraph holding `text` (none, for an empty string).
    fn paragraph(&self, prefix: &[u8], text: &str) -> Vec<u8> {
        let open = |out: &mut Vec<u8>, local: &[u8]| {
            out.push(b'<');
            out.extend_from_slice(prefix);
            out.extend_from_slice(local);
            out.push(b'>');
        };
        let close = |out: &mut Vec<u8>, local: &[u8]| {
            out.extend_from_slice(b"</");
            out.extend_from_slice(prefix);
            out.extend_from_slice(local);
            out.push(b'>');
        };
        let mut out = Vec::new();
        open(&mut out, b"p");
        out.extend_from_slice(&self.para);
        if !text.is_empty() {
            open(&mut out, b"r");
            out.extend_from_slice(&self.run);
            open(&mut out, b"t");
            out.extend_from_slice(escape_text(text).as_bytes());
            close(&mut out, b"t");
            close(&mut out, b"r");
        }
        out.extend_from_slice(&self.end);
        close(&mut out, b"p");
        out
    }
}

/// A text body holding `paragraphs`, with the body properties, the list
/// style and the look of the one at `body`.
fn text_body(tree: &RawTree, body: Option<usize>, prefix: &[u8], paragraphs: &[&str]) -> Vec<u8> {
    let kept = |local: &[u8]| {
        body.and_then(|b| child_element_named(tree, b, local))
            .map_or_else(
                || empty_element(prefix, local),
                |n| tree.bytes(tree.node(n).span).to_vec(),
            )
    };
    let look = Look::of(tree, body);
    let mut out = b"<".to_vec();
    out.extend_from_slice(prefix);
    out.extend_from_slice(b"txBody>");
    out.extend_from_slice(&kept(b"bodyPr"));
    out.extend_from_slice(&kept(b"lstStyle"));
    if paragraphs.is_empty() {
        out.extend_from_slice(&look.paragraph(prefix, ""));
    }
    for text in paragraphs {
        out.extend_from_slice(&look.paragraph(prefix, text));
    }
    out.extend_from_slice(b"</");
    out.extend_from_slice(prefix);
    out.extend_from_slice(b"txBody>");
    out
}

/// The cell at `tc` holding `paragraphs` as its text, everything else
/// about it as it was: its attributes, its `a:tcPr`, its extensions.
///
/// A text body is the first thing in a cell, so a cell with none is given
/// one directly after its start tag.
pub(super) fn cell_with_text(tree: &RawTree, tc: usize, paragraphs: &[&str]) -> Vec<u8> {
    let RawKind::Element {
        name,
        start_tag,
        empty_form,
        ..
    } = &tree.node(tc).kind
    else {
        return Vec::new();
    };
    let prefix = prefix_of(tree, tc);
    let body = child_element_named(tree, tc, b"txBody");
    let new_body = text_body(tree, body, &prefix, paragraphs);
    let src = tree.src();
    let span = tree.node(tc).span;
    let mut out = Vec::with_capacity(span.len() + new_body.len());
    if *empty_form {
        // `<a:tc/>`, opened to hold the body.
        let start = tree.bytes(*start_tag);
        let cut = start.len().saturating_sub(2);
        out.extend_from_slice(&start[..cut]);
        out.push(b'>');
        out.extend_from_slice(&new_body);
        out.extend_from_slice(b"</");
        out.extend_from_slice(name);
        out.push(b'>');
        return out;
    }
    let (from, to) = match body {
        Some(b) => (tree.node(b).span.start, tree.node(b).span.end),
        None => (start_tag.end, start_tag.end),
    };
    out.extend_from_slice(&src[span.start..from]);
    out.extend_from_slice(&new_body);
    out.extend_from_slice(&src[to..span.end]);
    out
}

/// A copy of the cell at `tc` with its text taken out: what a new row or
/// column is made of.
pub(super) fn emptied_cell(tree: &RawTree, tc: usize) -> Vec<u8> {
    cell_with_text(tree, tc, &[])
}
