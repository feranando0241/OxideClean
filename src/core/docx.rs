//! The text of a Word document (.docx), for the similarity comparison.
//!
//! A .docx is a zip archive; the body lives in `word/document.xml`. Only what
//! that needs is read here: the zip's central directory, one entry, stored or
//! deflated (via `flate2`, already built for `pdf-extract`), and the XML's
//! text. Headers, footers, footnotes and comments live in other entries and
//! are left out.

use flate2::read::DeflateDecoder;
use std::fs;
use std::io::Read;
use std::path::Path;

/// The zip entry holding the document's body.
const BODY: &str = "word/document.xml";
/// Most bytes `word/document.xml` may expand to. A real CV or thesis is a few
/// megabytes of XML; this stops a crafted file (a "zip bomb") from filling
/// memory.
const MAX_XML_BYTES: u64 = 64 * 1024 * 1024;

/// The text of the .docx at `path`, a paragraph per line. `None` if it can't
/// be read or isn't a .docx (an old binary .doc renamed, Word's `~$` lock
/// files, a damaged archive).
pub fn docx_text(path: &Path) -> Option<String> {
    let zip = fs::read(path).ok()?;
    let xml = zip_entry(&zip, BODY)?;
    Some(xml_text(&String::from_utf8(xml).ok()?))
}

/// Little-endian integers at `at`, `None` past the end.
fn u16_at(data: &[u8], at: usize) -> Option<usize> {
    Some(u16::from_le_bytes(data.get(at..at + 2)?.try_into().ok()?) as usize)
}
fn u32_at(data: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?) as usize)
}

/// The uncompressed bytes of the entry called `name` in the zip `data`.
// ponytail: no ZIP64 (archives over 4 GB or 65535 entries); a .docx never
// gets there. Such a file is read as unreadable, not misread.
fn zip_entry(data: &[u8], name: &str) -> Option<Vec<u8>> {
    // End of central directory: 22 bytes plus a comment of up to 64 KB, so
    // search for its signature backwards from the end.
    let eocd = (0..=data.len().checked_sub(22)?)
        .rev()
        .take(22 + 0xFFFF)
        .find(|&at| data[at..].starts_with(b"PK\x05\x06"))?;
    let entries = u16_at(data, eocd + 10)?;
    let mut at = u32_at(data, eocd + 16)?;

    for _ in 0..entries {
        if !data.get(at..)?.starts_with(b"PK\x01\x02") {
            return None;
        }
        let method = u16_at(data, at + 10)?;
        let packed = u32_at(data, at + 20)?;
        let name_len = u16_at(data, at + 28)?;
        let extra_len = u16_at(data, at + 30)?;
        let comment_len = u16_at(data, at + 32)?;
        let local = u32_at(data, at + 42)?;
        let entry_name = data.get(at + 46..at + 46 + name_len)?;

        if entry_name == name.as_bytes() {
            // The local header repeats name and extra field, with its own lengths.
            if !data.get(local..)?.starts_with(b"PK\x03\x04") {
                return None;
            }
            let start = local + 30 + u16_at(data, local + 26)? + u16_at(data, local + 28)?;
            let packed = data.get(start..start.checked_add(packed)?)?;
            return inflate(method, packed);
        }
        at += 46 + name_len + extra_len + comment_len;
    }
    None
}

/// An entry's bytes, by its compression method: 0 stored, 8 deflated.
fn inflate(method: usize, packed: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    match method {
        0 => out.extend_from_slice(packed),
        8 => {
            DeflateDecoder::new(packed)
                .take(MAX_XML_BYTES + 1)
                .read_to_end(&mut out)
                .ok()?;
        }
        _ => return None,
    }
    (out.len() as u64 <= MAX_XML_BYTES).then_some(out)
}

/// The text of WordprocessingML: what's inside `<w:t>` runs, a line break at
/// each paragraph end, and a space for tabs and line breaks. A word split
/// over several runs (Word does this after spell-checking or a format change)
/// comes back whole, since runs are joined with nothing in between. Field
/// codes (`instrText`, e.g. `HYPERLINK "mailto:…"`) and deleted text of
/// tracked changes (`delText`) are not part of what the reader sees, so they
/// are left out.
fn xml_text(xml: &str) -> String {
    let mut text = String::new();
    let mut in_run = false;
    let mut rest = xml;

    while let Some(open) = rest.find('<') {
        if in_run {
            push_unescaped(&mut text, &rest[..open]);
        }
        let Some(close) = rest[open..].find('>') else {
            break;
        };
        let tag = &rest[open + 1..open + close];
        rest = &rest[open + close + 1..];

        let closing = tag.starts_with('/');
        let self_closing = tag.ends_with('/');
        let name = tag
            .trim_start_matches('/')
            .split(|c: char| c.is_whitespace() || c == '/')
            .next()
            .unwrap_or("");
        match (name, closing) {
            ("w:t", false) => in_run = !self_closing,
            ("w:t", true) => in_run = false,
            ("w:p", true) => text.push('\n'),
            ("w:tab" | "w:br" | "w:cr", _) => text.push(' '),
            _ => {}
        }
    }
    text
}

/// Appends `raw` with XML's character references decoded (`&amp;`, `&#233;`…).
/// An unknown or broken reference is kept as written.
fn push_unescaped(out: &mut String, raw: &str) {
    let mut rest = raw;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        rest = &rest[amp..];
        let decoded = rest.find(';').and_then(|semi| {
            let c = match &rest[1..semi] {
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" => '\'',
                n if n.starts_with("#x") => char::from_u32(u32::from_str_radix(&n[2..], 16).ok()?)?,
                n if n.starts_with('#') => char::from_u32(n[1..].parse().ok()?)?,
                _ => return None,
            };
            Some((c, semi))
        });
        match decoded {
            Some((c, semi)) => {
                out.push(c);
                rest = &rest[semi + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
}

#[cfg(test)]
#[path = "../tests/core_docx.rs"]
mod tests;
