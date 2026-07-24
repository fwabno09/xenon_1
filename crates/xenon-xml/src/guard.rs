//! SEC-REQ-2 pre-parse hardening guard (SPEC-14; bound into the read path by
//! SPEC-03 IO-A5's "XML parser hardening is SPEC-14's" note).
//!
//! One forward pass over part bytes, before any real parsing:
//!
//! - rejects DTDs entirely (any `<!` construct that is not a comment or a
//!   CDATA section — `<!DOCTYPE`, `<!ENTITY`, … never reach a parser);
//! - permits no entity reference beyond the five built-ins
//!   (`&amp; &lt; &gt; &apos; &quot;`) and well-formed character references
//!   (`&#…;` / `&#x…;` up to U+10FFFF, surrogates excluded) — nothing is
//!   expanded, so expansion bombs cannot detonate here or later;
//! - enforces the SEC-REQ-2 ceilings: nesting depth 256, attributes per
//!   element 1024, name / attribute-value length 1 MiB, and total nodes per
//!   part (SPEC-01 DM-REQ-19: 2^22);
//! - runs in O(len) with O(1) memory (a depth counter, not a stack — end-tag
//!   *name matching* is the real parser's job, documented scope).
//!
//! Violations map to SPEC-03's malformed-part handling at the caller (retain
//! bytes, skip lift, diagnose — never process-level failure); the guard only
//! reports. It is a gate, not a validator: bytes it accepts may still be
//! rejected by the real parser (e.g. mismatched tag names, invalid UTF-8);
//! bytes it rejects are never parsed.

/// SEC-REQ-2 / DM-REQ-19 ceilings, configurable downward per DM-REQ-19.
#[derive(Debug, Clone)]
pub struct XmlLimits {
    /// Element nesting depth ceiling (SEC-REQ-2: 256).
    pub max_depth: u32,
    /// Attributes per element ceiling (SEC-REQ-2: 1,024).
    pub max_attrs_per_element: u32,
    /// Name length ceiling in bytes (SEC-REQ-2: 1 MiB).
    pub max_name_len: usize,
    /// Attribute-value length ceiling in bytes (SEC-REQ-2: 1 MiB).
    pub max_value_len: usize,
    /// Total nodes per part (SPEC-01 DM-REQ-19: 2^22).
    pub max_nodes: u64,
}

impl Default for XmlLimits {
    fn default() -> Self {
        XmlLimits {
            max_depth: 256,
            max_attrs_per_element: 1024,
            max_name_len: 1 << 20,
            max_value_len: 1 << 20,
            max_nodes: 1 << 22,
        }
    }
}

/// Why the guard rejected the bytes. `offset` is the byte position of the
/// offending construct (diagnostic detail for the malformed-part path).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GuardViolation {
    /// Any `<!…` other than comment/CDATA: DOCTYPE, ENTITY, … (SEC-REQ-2
    /// "reject DTDs entirely").
    DtdForbidden { offset: usize },
    /// Named entity reference outside the five built-ins (SEC-REQ-2 "no
    /// entity expansion beyond the five built-ins").
    EntityForbidden { offset: usize },
    /// Character reference that is not a valid scalar value.
    BadCharRef { offset: usize },
    /// Nesting depth ceiling breached.
    DepthCeiling { offset: usize },
    /// Attributes-per-element ceiling breached.
    AttrCountCeiling { offset: usize },
    /// Name length ceiling breached.
    NameLenCeiling { offset: usize },
    /// Attribute-value length ceiling breached.
    ValueLenCeiling { offset: usize },
    /// Total-nodes ceiling breached (DM-REQ-19).
    NodeCeiling { offset: usize },
    /// Structurally broken markup the scan cannot get past.
    Malformed { offset: usize, what: &'static str },
}

/// What a clean scan observed (real counts, usable for diagnostics).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuardReport {
    /// Nodes seen: elements, text runs, comments, PIs (incl. the XML
    /// declaration), CDATA sections.
    pub nodes: u64,
    /// Deepest element nesting observed.
    pub max_depth_seen: u32,
}

const REF_MAX_LEN: usize = 32; // longest legal ref is `&#x10FFFF;` — bound the scan

struct Scanner<'a> {
    b: &'a [u8],
    i: usize,
    limits: &'a XmlLimits,
    depth: u32,
    nodes: u64,
    max_depth_seen: u32,
    root_seen: bool,
}

/// Run the hardening scan. `Ok` means: no DTD, no non-built-in entity
/// reference, every SEC-REQ-2 ceiling respected, markup structurally
/// scannable with exactly one root element.
pub fn guard_scan(bytes: &[u8], limits: &XmlLimits) -> Result<GuardReport, GuardViolation> {
    let mut s = Scanner {
        b: bytes,
        i: 0,
        limits,
        depth: 0,
        nodes: 0,
        max_depth_seen: 0,
        root_seen: false,
    };
    s.run()
}

impl<'a> Scanner<'a> {
    fn run(&mut self) -> Result<GuardReport, GuardViolation> {
        while self.i < self.b.len() {
            if self.b[self.i] == b'<' {
                match self.b.get(self.i + 1) {
                    Some(b'?') => self.scan_pi()?,
                    Some(b'!') => self.scan_bang()?,
                    Some(b'/') => self.scan_end_tag()?,
                    Some(_) => self.scan_start_tag()?,
                    None => {
                        return Err(GuardViolation::Malformed {
                            offset: self.i,
                            what: "'<' at end of input",
                        })
                    }
                }
            } else {
                self.scan_text()?;
            }
        }
        if self.depth != 0 {
            return Err(GuardViolation::Malformed {
                offset: self.b.len(),
                what: "unclosed element at end of input",
            });
        }
        if !self.root_seen {
            return Err(GuardViolation::Malformed {
                offset: self.b.len(),
                what: "no root element",
            });
        }
        Ok(GuardReport {
            nodes: self.nodes,
            max_depth_seen: self.max_depth_seen,
        })
    }

    fn bump_node(&mut self, offset: usize) -> Result<(), GuardViolation> {
        self.nodes += 1;
        if self.nodes > self.limits.max_nodes {
            return Err(GuardViolation::NodeCeiling { offset });
        }
        Ok(())
    }

    /// Depth of `d` elements is legal while `d <= max_depth`.
    fn check_depth(&mut self, d: u32, offset: usize) -> Result<(), GuardViolation> {
        if d > self.limits.max_depth {
            return Err(GuardViolation::DepthCeiling { offset });
        }
        if d > self.max_depth_seen {
            self.max_depth_seen = d;
        }
        Ok(())
    }

    fn scan_to(&mut self, needle: &[u8], unterminated: &'static str) -> Result<(), GuardViolation> {
        let start = self.i;
        let mut j = self.i;
        while j + needle.len() <= self.b.len() {
            if &self.b[j..j + needle.len()] == needle {
                self.i = j + needle.len();
                return Ok(());
            }
            j += 1;
        }
        Err(GuardViolation::Malformed {
            offset: start,
            what: unterminated,
        })
    }

    /// `<?…?>` — processing instructions and the XML declaration.
    fn scan_pi(&mut self) -> Result<(), GuardViolation> {
        let at = self.i;
        self.i += 2;
        self.scan_to(b"?>", "unterminated processing instruction")?;
        self.bump_node(at)
    }

    /// `<!…` — comment and CDATA pass; everything else is DTD machinery.
    fn scan_bang(&mut self) -> Result<(), GuardViolation> {
        let at = self.i;
        if self.b[self.i..].starts_with(b"<!--") {
            self.i += 4;
            self.scan_to(b"-->", "unterminated comment")?;
            return self.bump_node(at);
        }
        if self.b[self.i..].starts_with(b"<![CDATA[") {
            if self.depth == 0 {
                return Err(GuardViolation::Malformed {
                    offset: at,
                    what: "CDATA section outside root element",
                });
            }
            self.i += 9;
            self.scan_to(b"]]>", "unterminated CDATA section")?;
            return self.bump_node(at);
        }
        Err(GuardViolation::DtdForbidden { offset: at })
    }

    fn scan_name(&mut self, of: &'static str) -> Result<(), GuardViolation> {
        let start = self.i;
        while self.i < self.b.len() && !is_name_delim(self.b[self.i]) {
            self.i += 1;
        }
        if self.i == start {
            return Err(GuardViolation::Malformed {
                offset: start,
                what: of,
            });
        }
        if self.i - start > self.limits.max_name_len {
            return Err(GuardViolation::NameLenCeiling { offset: start });
        }
        Ok(())
    }

    fn skip_ws(&mut self) {
        while self.i < self.b.len() && self.b[self.i].is_ascii_whitespace() {
            self.i += 1;
        }
    }

    fn scan_end_tag(&mut self) -> Result<(), GuardViolation> {
        let at = self.i;
        self.i += 2;
        self.scan_name("end tag with empty name")?;
        self.skip_ws();
        if self.b.get(self.i) != Some(&b'>') {
            return Err(GuardViolation::Malformed {
                offset: at,
                what: "unterminated end tag",
            });
        }
        self.i += 1;
        if self.depth == 0 {
            return Err(GuardViolation::Malformed {
                offset: at,
                what: "end tag without matching start tag",
            });
        }
        self.depth -= 1;
        Ok(())
    }

    fn scan_start_tag(&mut self) -> Result<(), GuardViolation> {
        let at = self.i;
        if self.root_seen && self.depth == 0 {
            return Err(GuardViolation::Malformed {
                offset: at,
                what: "second root element",
            });
        }
        self.i += 1;
        self.scan_name("start tag with empty name")?;
        let mut attrs: u32 = 0;
        loop {
            self.skip_ws();
            match self.b.get(self.i) {
                None => {
                    return Err(GuardViolation::Malformed {
                        offset: at,
                        what: "unterminated start tag",
                    })
                }
                Some(b'/') => {
                    if self.b.get(self.i + 1) != Some(&b'>') {
                        return Err(GuardViolation::Malformed {
                            offset: self.i,
                            what: "'/' not followed by '>' in start tag",
                        });
                    }
                    // Empty element: occupies depth+1 as a leaf.
                    self.check_depth(self.depth + 1, at)?;
                    self.bump_node(at)?;
                    self.root_seen = true;
                    self.i += 2;
                    return Ok(());
                }
                Some(b'>') => {
                    self.depth += 1;
                    self.check_depth(self.depth, at)?;
                    self.bump_node(at)?;
                    self.root_seen = true;
                    self.i += 1;
                    return Ok(());
                }
                Some(_) => {
                    self.scan_attr()?;
                    attrs += 1;
                    if attrs > self.limits.max_attrs_per_element {
                        return Err(GuardViolation::AttrCountCeiling { offset: at });
                    }
                }
            }
        }
    }

    fn scan_attr(&mut self) -> Result<(), GuardViolation> {
        self.scan_name("attribute with empty name")?;
        self.skip_ws();
        if self.b.get(self.i) != Some(&b'=') {
            return Err(GuardViolation::Malformed {
                offset: self.i,
                what: "attribute without '='",
            });
        }
        self.i += 1;
        self.skip_ws();
        let quote = match self.b.get(self.i) {
            Some(&q @ (b'"' | b'\'')) => q,
            _ => {
                return Err(GuardViolation::Malformed {
                    offset: self.i,
                    what: "unquoted attribute value",
                })
            }
        };
        self.i += 1;
        let vstart = self.i;
        loop {
            match self.b.get(self.i) {
                None => {
                    return Err(GuardViolation::Malformed {
                        offset: vstart,
                        what: "unterminated attribute value",
                    })
                }
                Some(&c) if c == quote => {
                    if self.i - vstart > self.limits.max_value_len {
                        return Err(GuardViolation::ValueLenCeiling { offset: vstart });
                    }
                    self.i += 1;
                    return Ok(());
                }
                Some(b'<') => {
                    return Err(GuardViolation::Malformed {
                        offset: self.i,
                        what: "'<' in attribute value",
                    })
                }
                Some(b'&') => self.scan_ref()?,
                Some(_) => self.i += 1,
            }
        }
    }

    /// Text run between markup. At depth 0 only whitespace is legal, which
    /// also keeps entity references outside the root rejected.
    fn scan_text(&mut self) -> Result<(), GuardViolation> {
        let start = self.i;
        let mut non_ws = false;
        while self.i < self.b.len() && self.b[self.i] != b'<' {
            match self.b[self.i] {
                b'&' => {
                    non_ws = true;
                    self.scan_ref()?;
                }
                c => {
                    if !c.is_ascii_whitespace() {
                        non_ws = true;
                    }
                    self.i += 1;
                }
            }
        }
        if self.depth == 0 {
            if non_ws {
                return Err(GuardViolation::Malformed {
                    offset: start,
                    what: "non-whitespace text outside root element",
                });
            }
            return Ok(()); // inter-markup whitespace is not a node
        }
        self.bump_node(start)
    }

    /// `&…;` — the five built-ins and character references only.
    fn scan_ref(&mut self) -> Result<(), GuardViolation> {
        let at = self.i; // points at '&'
        let end = usize::min(self.i + REF_MAX_LEN, self.b.len());
        let semi = match self.b[self.i..end].iter().position(|&c| c == b';') {
            Some(rel) => self.i + rel,
            None => {
                return Err(GuardViolation::Malformed {
                    offset: at,
                    what: "unterminated reference ('&' without ';')",
                })
            }
        };
        let body = &self.b[self.i + 1..semi];
        if let Some(digits) = body.strip_prefix(b"#") {
            let value = parse_char_ref(digits).ok_or(GuardViolation::BadCharRef { offset: at })?;
            let surrogate = (0xD800..=0xDFFF).contains(&value);
            if value == 0 || value > 0x0010_FFFF || surrogate {
                return Err(GuardViolation::BadCharRef { offset: at });
            }
        } else {
            const BUILTINS: [&[u8]; 5] = [b"amp", b"lt", b"gt", b"apos", b"quot"];
            if !BUILTINS.contains(&body) {
                return Err(GuardViolation::EntityForbidden { offset: at });
            }
        }
        self.i = semi + 1;
        Ok(())
    }
}

fn is_name_delim(c: u8) -> bool {
    c.is_ascii_whitespace() || matches!(c, b'/' | b'>' | b'=' | b'"' | b'\'' | b'<' | b'&')
}

/// `#…` digits of a character reference -> scalar value, or None.
fn parse_char_ref(digits: &[u8]) -> Option<u32> {
    let (radix, digits) = match digits.strip_prefix(b"x") {
        Some(hex) => (16, hex),
        None => (10, digits),
    };
    if digits.is_empty() || digits.len() > 8 {
        return None;
    }
    let s = core::str::from_utf8(digits).ok()?;
    u32::from_str_radix(s, radix).ok()
}
