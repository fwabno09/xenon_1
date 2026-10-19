//! The smallest slice of HTTP/1.1 this viewer actually needs, hand-rolled
//! over [`std::net::TcpListener`].
//!
//! **Why hand-rolled rather than a crate.** ARCH-REQ-18 locks the
//! workspace dependency manifest to exact pins admitted through a scored
//! intake under `docs/decisions/`; admitting an HTTP server crate is a
//! real dependency decision with its own transitive-surface and licence
//! review, not something this crate gets to do on its own initiative. The
//! subset below is small enough to read in one sitting and is used only
//! against a loopback-bound listener (see [`crate::serve`]'s own
//! VV-INV-2 note), which is what makes "implement the 5% we need" a
//! defensible call here rather than a reckless one.
//!
//! **What this implements**: HTTP/1.1 request line + headers, `GET` and
//! `POST`, `Content-Length`-delimited request bodies, and fixed-length
//! responses with `Connection: close`. Percent-decoding for query values.
//!
//! **What this deliberately does NOT implement, stated plainly rather than
//! silently missing**: keep-alive/pipelining (every response closes the
//! connection), chunked transfer-encoding in either direction, TLS,
//! compression, ranges, conditional requests, multipart bodies, HTTP/2,
//! and cookies. A request using any of them is not "handled badly" -- the
//! unsupported ones simply never arise, because the only client is this
//! crate's own bundled page talking to its own loopback listener. If this
//! surface ever becomes reachable by anything else, that is the moment to
//! revisit the dependency question rather than grow this file.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;

/// A parsed request: method, path (query stripped), and decoded query
/// pairs. `BTreeMap` rather than `HashMap` per this workspace's own
/// determinism lint (`clippy.toml` disallows `HashMap`/`HashSet`).
pub struct Request {
    pub method: String,
    pub path: String,
    pub query: BTreeMap<String, String>,
    pub body: Vec<u8>,
}

/// Read one request off `stream`. `Ok(None)` means the peer closed without
/// sending anything (a browser probing and giving up), which is normal and
/// not an error worth logging.
///
/// # Errors
/// Any underlying socket read failure, or a request line/`Content-Length`
/// this subset cannot parse.
pub fn read_request(stream: &TcpStream) -> std::io::Result<Option<Request>> {
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    if reader.read_line(&mut line)? == 0 {
        return Ok(None);
    }

    let mut parts = line.split_whitespace();
    let (Some(method), Some(target)) = (parts.next(), parts.next()) else {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "malformed HTTP request line",
        ));
    };
    let method = method.to_string();

    // Headers: read to the blank line, keeping only what this subset uses.
    let mut content_length = 0usize;
    loop {
        let mut header = String::new();
        if reader.read_line(&mut header)? == 0 {
            break;
        }
        let header = header.trim_end();
        if header.is_empty() {
            break;
        }
        if let Some((name, value)) = header.split_once(':') {
            if name.eq_ignore_ascii_case("content-length") {
                content_length = value.trim().parse::<usize>().map_err(|_| {
                    std::io::Error::new(
                        std::io::ErrorKind::InvalidData,
                        "unparseable Content-Length",
                    )
                })?;
            }
        }
    }

    // A hostile or buggy client could declare an enormous body; this
    // listener is loopback-only, but bounding it anyway costs one line and
    // keeps a typo from trying to allocate a gigabyte.
    // Raised from 8 MiB when picture fills arrived. An image travels to
    // the engine base64-encoded, which costs a third on top, so an 8 MiB
    // body capped embeddable images at about 6 MiB -- a transport limit
    // standing in front of the engine's own, deliberate 32 MiB ceiling
    // (`xenon_model::edit::MAX_EMBEDDED_IMAGE_BYTES`). 48 MiB puts the
    // engine's limit back in charge, which is where the decision belongs.
    //
    // This is an allocation sized from a client-supplied Content-Length,
    // so the number matters: the listener binds loopback only (VV-INV-2)
    // and is started by the person using it, which is the whole reason a
    // figure this large is acceptable here and would not be on a socket
    // anyone else can reach.
    const MAX_BODY: usize = 48 * 1024 * 1024;
    let mut body = Vec::new();
    if content_length > 0 {
        if content_length > MAX_BODY {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "request body over this viewer's 8 MiB bound",
            ));
        }
        body.resize(content_length, 0);
        reader.read_exact(&mut body)?;
    }

    let (path, query) = match target.split_once('?') {
        Some((p, q)) => (p.to_string(), parse_query(q)),
        None => (target.to_string(), BTreeMap::new()),
    };

    Ok(Some(Request {
        method,
        path,
        query,
        body,
    }))
}

/// `a=1&b=hello%20world` into decoded pairs. A key with no `=` maps to an
/// empty value; a malformed percent-escape is left verbatim rather than
/// rejected (this is a local UI's own query string, not a security
/// boundary -- the security boundary is that the deck bytes go through
/// the real engine, and that this listener is loopback-only).
fn parse_query(raw: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for pair in raw.split('&').filter(|p| !p.is_empty()) {
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        out.insert(percent_decode(k), percent_decode(v));
    }
    out
}

fn percent_decode(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                let hi = (bytes[i + 1] as char).to_digit(16);
                let lo = (bytes[i + 2] as char).to_digit(16);
                match (hi, lo) {
                    (Some(hi), Some(lo)) => {
                        // Both digits are 0..=15 by construction, so the
                        // cast cannot truncate.
                        #[allow(clippy::cast_possible_truncation)]
                        out.push((hi * 16 + lo) as u8);
                        i += 3;
                    }
                    _ => {
                        out.push(bytes[i]);
                        i += 1;
                    }
                }
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Write a fixed-length response and close. `content_type` goes out
/// verbatim; `body` is written as-is (PNG bytes and JSON text both).
///
/// # Errors
/// Any underlying socket write failure.
pub fn respond(
    stream: &mut TcpStream,
    status: u16,
    content_type: &str,
    body: &[u8],
) -> std::io::Result<()> {
    respond_with(stream, status, content_type, &[], body)
}

/// [`respond`] plus caller-supplied headers, for the one response that
/// needs them: the saved-deck download's `Content-Disposition`.
///
/// **Header values are filtered, not trusted.** The saved filename is
/// derived from a path a user typed, and a CR or LF inside a header value
/// is how one response becomes two. Any byte outside printable ASCII is
/// dropped from the value here rather than escaped -- the only value this
/// crate sends is a filename, and a filename missing a control character
/// is still a filename. Header *names* are this crate's own literals and
/// are not filtered.
///
/// # Errors
/// Any underlying socket write failure.
pub fn respond_with(
    stream: &mut TcpStream,
    status: u16,
    content_type: &str,
    extra: &[(&str, String)],
    body: &[u8],
) -> std::io::Result<()> {
    let reason = match status {
        200 => "OK",
        // `/api/verify/result` polled before its job finished.
        202 => "Accepted",
        400 => "Bad Request",
        404 => "Not Found",
        // `/api/save/to` refusing to overwrite a file that already exists.
        409 => "Conflict",
        500 => "Internal Server Error",
        // The accept loop's connection-thread cap (see `crate::serve_on`).
        503 => "Service Unavailable",
        _ => "Unknown",
    };
    let mut head = format!(
        "HTTP/1.1 {status} {reason}\r\n\
         Content-Type: {content_type}\r\n\
         Content-Length: {}\r\n\
         Cache-Control: no-store\r\n\
         Connection: close\r\n",
        body.len()
    );
    for (name, value) in extra {
        let safe: String = value.chars().filter(|c| (' '..='~').contains(c)).collect();
        head.push_str(name);
        head.push_str(": ");
        head.push_str(&safe);
        head.push_str("\r\n");
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes())?;
    stream.write_all(body)?;
    stream.flush()
}

/// JSON string escaping for the small, engine-derived strings this viewer
/// puts into its own responses (file paths, `E_*` codes, messages).
/// `xenon-core` owns the real canonical JSON writer for engine payloads --
/// this is only for the thin envelope this crate adds around them.
pub fn json_escape(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() + 2);
    for c in raw.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn percent_decode_handles_escapes_plus_and_malformed_tails() {
        assert_eq!(percent_decode("hello%20world"), "hello world");
        assert_eq!(percent_decode("a+b"), "a b");
        assert_eq!(percent_decode("C%3A%5Cdecks%5Ca.pptx"), "C:\\decks\\a.pptx");
        // A truncated escape at the very end is kept verbatim, not dropped
        // and not a panic -- the property that matters for a path box a
        // human is mid-typing into.
        assert_eq!(percent_decode("abc%"), "abc%");
        assert_eq!(percent_decode("abc%2"), "abc%2");
        assert_eq!(percent_decode("abc%zz"), "abc%zz");
    }

    #[test]
    fn parse_query_splits_pairs_and_tolerates_a_bare_key() {
        let q = parse_query("path=%2Ftmp%2Fa.pptx&scale=1.5&bare");
        assert_eq!(q.get("path").map(String::as_str), Some("/tmp/a.pptx"));
        assert_eq!(q.get("scale").map(String::as_str), Some("1.5"));
        assert_eq!(q.get("bare").map(String::as_str), Some(""));
    }

    #[test]
    fn json_escape_covers_quotes_backslashes_and_controls() {
        assert_eq!(json_escape(r#"a"b"#), r#"a\"b"#);
        assert_eq!(json_escape(r"C:\decks"), r"C:\\decks");
        assert_eq!(json_escape("line\nbreak"), "line\\nbreak");
        assert_eq!(json_escape("bell\u{7}"), "bell\\u0007");
    }
}
