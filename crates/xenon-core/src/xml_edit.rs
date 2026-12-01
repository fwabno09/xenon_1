//! An editable copy of one XML part, for edits that reach all over it.
//!
//! Built from a [`RawTree`] and written back byte for byte wherever it was
//! not changed: a start tag is kept as authored until one of its attributes
//! is set, and text, comments and references are kept as raw bytes.

use xenon_xml::rawtree::{RawKind, RawTree};

/// An element, or anything else kept verbatim.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Node {
    El(El),
    Raw(Vec<u8>),
}

/// One element.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct El {
    name: String,
    attrs: Vec<(String, String)>,
    /// The authored start tag, until an attribute changes.
    start: Option<Vec<u8>>,
    empty_form: bool,
    end: Option<Vec<u8>>,
    pub children: Vec<Node>,
}

impl El {
    /// A new element. Attribute values must already be escaped.
    pub fn new(name: &str, attrs: &[(&str, &str)]) -> El {
        El {
            name: name.to_string(),
            attrs: attrs
                .iter()
                .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
                .collect(),
            start: None,
            empty_form: true,
            end: None,
            children: Vec::new(),
        }
    }

    pub fn with(mut self, child: El) -> El {
        self.children.push(Node::El(child));
        self
    }

    /// The name without its prefix.
    pub fn local(&self) -> &str {
        self.name.rsplit(':').next().unwrap_or(&self.name)
    }

    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }

    pub fn set(&mut self, name: &str, value: &str) {
        if self.attr(name) == Some(value) {
            return;
        }
        match self.attrs.iter_mut().find(|(k, _)| k == name) {
            Some(found) => found.1 = value.to_string(),
            None => self.attrs.push((name.to_string(), value.to_string())),
        }
        self.start = None;
    }

    pub fn elements(&self) -> impl Iterator<Item = &El> {
        self.children.iter().filter_map(|n| match n {
            Node::El(e) => Some(e),
            Node::Raw(_) => None,
        })
    }

    pub fn elements_mut(&mut self) -> impl Iterator<Item = &mut El> {
        self.children.iter_mut().filter_map(|n| match n {
            Node::El(e) => Some(e),
            Node::Raw(_) => None,
        })
    }

    pub fn child(&self, local: &str) -> Option<&El> {
        self.elements().find(|e| e.local() == local)
    }

    pub fn child_mut(&mut self, local: &str) -> Option<&mut El> {
        self.elements_mut().find(|e| e.local() == local)
    }

    pub fn path(&self, locals: &[&str]) -> Option<&El> {
        locals.iter().try_fold(self, |at, local| at.child(local))
    }

    pub fn path_mut(&mut self, locals: &[&str]) -> Option<&mut El> {
        locals
            .iter()
            .try_fold(self, |at, local| at.child_mut(local))
    }

    pub fn remove(&mut self, locals: &[&str]) {
        self.children
            .retain(|n| !matches!(n, Node::El(e) if locals.contains(&e.local())));
    }

    /// Add `child` ahead of the first existing child named in `before`, or
    /// last when there is none.
    pub fn insert_before(&mut self, before: &[&str], child: El) {
        let at = self
            .children
            .iter()
            .position(|n| matches!(n, Node::El(e) if before.contains(&e.local())))
            .unwrap_or(self.children.len());
        self.children.insert(at, Node::El(child));
    }

    /// Add `child` after the last existing child named in `after`, or first
    /// when there is none.
    pub fn insert_after(&mut self, after: &[&str], child: El) {
        let at = self
            .children
            .iter()
            .rposition(|n| matches!(n, Node::El(e) if after.contains(&e.local())))
            .map_or(0, |i| i + 1);
        self.children.insert(at, Node::El(child));
    }

    pub fn write(&self, out: &mut Vec<u8>) {
        let closed = self.children.is_empty();
        match &self.start {
            Some(tag) => {
                if self.empty_form && !closed {
                    let body = tag.strip_suffix(b"/>").unwrap_or(tag);
                    out.extend_from_slice(body.trim_ascii_end());
                    out.push(b'>');
                } else {
                    out.extend_from_slice(tag);
                }
            }
            None => {
                out.push(b'<');
                out.extend_from_slice(self.name.as_bytes());
                for (key, value) in &self.attrs {
                    // A value authored between single quotes may hold a
                    // double one.
                    let value = value.replace('"', "&quot;");
                    out.extend_from_slice(format!(" {key}=\"{value}\"").as_bytes());
                }
                out.extend_from_slice(if self.empty_form && closed {
                    b"/>".as_slice()
                } else {
                    b">".as_slice()
                });
            }
        }
        for child in &self.children {
            match child {
                Node::El(e) => e.write(out),
                Node::Raw(bytes) => out.extend_from_slice(bytes),
            }
        }
        if self.empty_form && closed {
            return;
        }
        match &self.end {
            Some(tag) => out.extend_from_slice(tag),
            None => out.extend_from_slice(format!("</{}>", self.name).as_bytes()),
        }
    }
}

/// A part: its root element and what is either side of it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Doc {
    before: Vec<u8>,
    after: Vec<u8>,
    pub root: El,
}

impl Doc {
    pub fn read(tree: &RawTree) -> Option<Doc> {
        let root = tree.root_index();
        let span = tree.node(root).span;
        Some(Doc {
            before: tree.src().get(..span.start)?.to_vec(),
            after: tree.src().get(span.end..)?.to_vec(),
            root: read_el(tree, root)?,
        })
    }

    pub fn write(&self) -> Vec<u8> {
        let mut out = self.before.clone();
        self.root.write(&mut out);
        out.extend_from_slice(&self.after);
        out
    }

    /// Declare a namespace prefix on the root, unless it is declared there.
    pub fn declare(&mut self, prefix: &str, uri: &str) {
        let key = format!("xmlns:{prefix}");
        if self.root.attr(&key).is_none() {
            self.root.set(&key, uri);
        }
    }
}

// Recursion is bounded by the parser's own depth guard.
fn read_el(tree: &RawTree, index: usize) -> Option<El> {
    let RawKind::Element {
        name,
        attrs,
        empty_form,
        start_tag,
        end_tag,
        children,
    } = &tree.node(index).kind
    else {
        return None;
    };
    let mut kept = Vec::new();
    let mut at = start_tag.end;
    for &child in children {
        let node = tree.node(child);
        if node.span.start > at {
            kept.push(Node::Raw(tree.src().get(at..node.span.start)?.to_vec()));
        }
        kept.push(match node.kind {
            RawKind::Element { .. } => Node::El(read_el(tree, child)?),
            _ => Node::Raw(tree.bytes(node.span).to_vec()),
        });
        at = node.span.end;
    }
    if let Some(end) = end_tag {
        if end.start > at {
            kept.push(Node::Raw(tree.src().get(at..end.start)?.to_vec()));
        }
    }
    Some(El {
        name: String::from_utf8(name.clone()).ok()?,
        attrs: attrs
            .iter()
            .map(|a| {
                Some((
                    String::from_utf8(a.name.clone()).ok()?,
                    String::from_utf8(a.value_raw.clone()).ok()?,
                ))
            })
            .collect::<Option<Vec<_>>>()?,
        start: Some(tree.bytes(*start_tag).to_vec()),
        empty_form: *empty_form,
        end: end_tag.map(|span| tree.bytes(span).to_vec()),
        children: kept,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::{Doc, El};
    use xenon_xml::guard::XmlLimits;
    use xenon_xml::rawtree::RawTree;

    fn doc(src: &str) -> Doc {
        Doc::read(&RawTree::parse(src.as_bytes(), &XmlLimits::default()).expect("parses"))
            .expect("reads")
    }

    #[test]
    fn untouched_bytes_are_kept_and_changes_are_well_formed() {
        let src = "<?xml version=\"1.0\"?>\r\n<a:r  q='1'><a:e /> &amp; <a:f></a:f><!--c--><a:g/></a:r>\n";
        let mut d = doc(src);
        assert_eq!(String::from_utf8(d.write()).expect("utf8"), src);
        if let Some(e) = d.root.child_mut("e") {
            e.children
                .push(super::Node::El(El::new("a:new", &[("v", "2")])));
        }
        if let Some(g) = d.root.child_mut("g") {
            g.set("k", "3");
        }
        assert_eq!(
            String::from_utf8(d.write()).expect("utf8"),
            "<?xml version=\"1.0\"?>\r\n<a:r  q='1'><a:e><a:new v=\"2\"/></a:e> &amp; <a:f></a:f><!--c--><a:g k=\"3\"/></a:r>\n"
        );
    }
}
