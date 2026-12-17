//! Unit tests for `src/core/docx.rs`, loaded there as its `tests` module.

use super::*;
use crate::core::similarity::find_similar_documents;
use crate::core::test_support::{file_info, no_progress, temp_dir};
use flate2::Compression;
use flate2::write::DeflateEncoder;
use std::io::Write;
use std::path::PathBuf;

/// A minimal zip with `entries` as `(name, content, deflated)`, an extra
/// field and a comment on every entry and on the archive, like some tools
/// add, and no CRCs (the reader doesn't check them).
fn zip(entries: &[(&str, &[u8], bool)]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, content, deflated) in entries {
        let packed = if *deflated {
            let mut enc = DeflateEncoder::new(Vec::new(), Compression::default());
            enc.write_all(content).unwrap();
            enc.finish().unwrap()
        } else {
            content.to_vec()
        };
        let method: u16 = if *deflated { 8 } else { 0 };
        let local = out.len() as u32;
        let extra = b"xx"; // an extra field, so offsets must account for it

        out.extend(b"PK\x03\x04");
        out.extend([20, 0, 0, 0]);
        out.extend(method.to_le_bytes());
        out.extend([0; 8]); // time, date, crc
        out.extend((packed.len() as u32).to_le_bytes());
        out.extend((content.len() as u32).to_le_bytes());
        out.extend((name.len() as u16).to_le_bytes());
        out.extend((extra.len() as u16).to_le_bytes());
        out.extend(name.as_bytes());
        out.extend(extra);
        out.extend(&packed);

        central.extend(b"PK\x01\x02");
        central.extend([20, 0, 20, 0, 0, 0]);
        central.extend(method.to_le_bytes());
        central.extend([0; 8]);
        central.extend((packed.len() as u32).to_le_bytes());
        central.extend((content.len() as u32).to_le_bytes());
        central.extend((name.len() as u16).to_le_bytes());
        // Lengths that differ, so skipping to the next entry must add both
        let (central_extra, entry_comment) = (b"yyyy", b"entry note");
        central.extend((central_extra.len() as u16).to_le_bytes());
        central.extend((entry_comment.len() as u16).to_le_bytes());
        central.extend([0; 8]); // disk, attributes
        central.extend(local.to_le_bytes());
        central.extend(name.as_bytes());
        central.extend(central_extra);
        central.extend(entry_comment);
    }
    let central_at = out.len() as u32;
    let comment = b"made by a test";
    out.extend(&central);
    out.extend(b"PK\x05\x06");
    out.extend([0; 4]);
    out.extend((entries.len() as u16).to_le_bytes());
    out.extend((entries.len() as u16).to_le_bytes());
    out.extend((central.len() as u32).to_le_bytes());
    out.extend(central_at.to_le_bytes());
    out.extend((comment.len() as u16).to_le_bytes());
    out.extend(comment);
    out
}

/// `word/document.xml` with `body` inside `<w:body>`.
fn document_xml(body: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>{body}</w:body></w:document>"#
    )
}

/// Writes a .docx with `body` to `dir/name`.
fn write_docx(dir: &Path, name: &str, body: &str, deflated: bool) -> PathBuf {
    let xml = document_xml(body);
    let path = dir.join(name);
    let bytes = zip(&[
        ("[Content_Types].xml", b"<Types/>", deflated),
        (BODY, xml.as_bytes(), deflated),
    ]);
    fs::write(&path, bytes).unwrap();
    path
}

const BODY_XML: &str = r#"<w:p><w:pPr><w:pStyle w:val="Title"/></w:pPr><w:r><w:t>Expe</w:t></w:r><w:proofErr w:type="spellStart"/><w:r><w:rPr><w:b/></w:rPr><w:t>riencia</w:t></w:r></w:p><w:p><w:r><w:t xml:space="preserve">Rust </w:t></w:r><w:r><w:tab/><w:t>&amp; C&#243;digo&#x21;</w:t></w:r><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText>HYPERLINK "mailto:x@y.z"</w:instrText></w:r><w:del><w:r><w:delText>borrado</w:delText></w:r></w:del><w:r><w:br/><w:t>fin</w:t></w:r></w:p><w:p><w:r><w:t>&lt;a&gt; &quot;b&quot; &apos;c&apos;</w:t></w:r></w:p>"#;

#[test]
fn reads_runs_paragraphs_and_entities_from_stored_and_deflated_files() {
    let dir = temp_dir("docx_text");
    for deflated in [false, true] {
        let path = write_docx(&dir, "cv.docx", BODY_XML, deflated);
        assert_eq!(
            docx_text(&path).as_deref(),
            Some("Experiencia\nRust  & Código! fin\n<a> \"b\" 'c'\n"),
            "deflated: {deflated}"
        );
    }
}

#[test]
fn files_that_are_not_a_docx_have_no_text() {
    let dir = temp_dir("docx_not_docx");
    // Word's lock file next to an open document: a few bytes, not a zip
    let lock = dir.join("~$cv.docx");
    fs::write(&lock, b"\x0aAndres     ").unwrap();
    // A zip without word/document.xml (e.g. an .xlsx renamed)
    let other = dir.join("sheet.docx");
    fs::write(&other, zip(&[("xl/workbook.xml", b"<w/>", true)])).unwrap();
    // A docx cut short, as from an interrupted download
    let full = write_docx(&dir, "full.docx", BODY_XML, true);
    let cut = dir.join("cut.docx");
    fs::write(&cut, &fs::read(&full).unwrap()[..60]).unwrap();

    for path in [&lock, &other, &cut, &dir.join("missing.docx")] {
        assert_eq!(docx_text(path), None, "{}", path.display());
    }
}

#[test]
fn a_body_that_expands_past_64_mb_is_refused_and_a_big_real_one_is_read() {
    // Written out, not MAX_XML_BYTES: changing the limit must fail this test
    const LIMIT: usize = 64 * 1024 * 1024;
    // A few KB on disk that would expand past the limit
    let huge = vec![b' '; LIMIT + 1];
    let bomb = zip(&[(BODY, &huge, true)]);
    assert!(bomb.len() < 1024 * 1024);
    assert_eq!(zip_entry(&bomb, BODY), None);
    // A long thesis is a few MB of XML, well under it
    let big = vec![b' '; 8 * 1024 * 1024];
    let read = zip_entry(&zip(&[(BODY, &big, true)]), BODY);
    assert_eq!(read.map(|xml| xml.len()), Some(big.len()));
}

#[test]
fn a_docx_and_a_text_file_with_the_same_words_score_100() {
    let dir = temp_dir("docx_similarity");
    let docx = write_docx(
        &dir,
        "cv.docx",
        "<w:p><w:r><w:t>Ingeniero de software con experiencia en Rust y sistemas embebidos</w:t></w:r></w:p>",
        true,
    );
    let txt = dir.join("cv.txt");
    fs::write(
        &txt,
        "Ingeniero de software, con experiencia en Rust y sistemas embebidos.",
    )
    .unwrap();

    let found =
        find_similar_documents(&file_info(&txt), &[file_info(&docx)], 0.0, &no_progress).unwrap();

    assert_eq!(found.unreadable, 0);
    assert!(found.matches[0].similarity_percentage >= 99.95);
}
