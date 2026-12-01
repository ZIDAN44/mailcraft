//! An Office or OpenDocument attachment read for its preview: the input as the whole file, and
//! (more often reaching the XML readers) as the parts of a zip made around it. The first byte
//! picks the kind of file; the rest, split at the first NUL, is the content part and the styles
//! part (the workbook's or presentation's list for Office files).
#![no_main]

use libfuzzer_sys::fuzz_target;
use mailcraft_mime::office;

const NAMES: [&str; 6] = ["a.docx", "a.xlsx", "a.pptx", "a.odt", "a.ods", "a.odp"];

/// A zip of these parts, stored, each with its CRC-32 (`craft-odf` checks it for OpenDocument
/// files), as the preview's readers take it.
fn zip(parts: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut dir = Vec::new();
    for (name, body) in parts {
        let (Ok(local), Ok(len), Ok(name_len)) = (u32::try_from(out.len()), u32::try_from(body.len()), u16::try_from(name.len())) else {
            return Vec::new();
        };
        let crc = crc32fast::hash(body).to_le_bytes();
        out.extend_from_slice(b"PK\x03\x04\x14\0\0\0\0\0\0\0\0\0");
        out.extend_from_slice(&crc);
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&name_len.to_le_bytes());
        out.extend_from_slice(&[0, 0]);
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(body);
        dir.extend_from_slice(b"PK\x01\x02\x14\0\x14\0\0\0\0\0\0\0\0\0");
        dir.extend_from_slice(&crc);
        dir.extend_from_slice(&len.to_le_bytes());
        dir.extend_from_slice(&len.to_le_bytes());
        dir.extend_from_slice(&name_len.to_le_bytes());
        dir.extend_from_slice(&[0; 12]);
        dir.extend_from_slice(&local.to_le_bytes());
        dir.extend_from_slice(name.as_bytes());
    }
    let (Ok(at), Ok(n), Ok(dir_len)) = (u32::try_from(out.len()), u16::try_from(parts.len()), u32::try_from(dir.len())) else {
        return Vec::new();
    };
    out.extend_from_slice(&dir);
    out.extend_from_slice(b"PK\x05\x06\0\0\0\0");
    out.extend_from_slice(&n.to_le_bytes());
    out.extend_from_slice(&n.to_le_bytes());
    out.extend_from_slice(&dir_len.to_le_bytes());
    out.extend_from_slice(&at.to_le_bytes());
    out.extend_from_slice(&[0, 0]);
    out
}

fuzz_target!(|input: &[u8]| {
    for name in NAMES {
        let _ = office::preview(name, "", input);
    }
    let Some((&pick, rest)) = input.split_first() else { return };
    let (content, other) = match rest.iter().position(|&b| b == 0) {
        Some(at) => (rest.get(..at).unwrap_or_default(), rest.get(at + 1..).unwrap_or_default()),
        None => (rest, &[][..]),
    };
    let rels = br#"<Relationships><Relationship Id="rId1" Target="part.xml"/></Relationships>"#;
    let (name, parts): (&str, Vec<(&str, &[u8])>) = match pick % 6 {
        0 => ("a.docx", vec![("word/document.xml", content)]),
        1 => (
            "a.xlsx",
            vec![("xl/workbook.xml", other), ("xl/_rels/workbook.xml.rels", rels), ("xl/part.xml", content), ("xl/sharedStrings.xml", content)],
        ),
        2 => ("a.pptx", vec![("ppt/presentation.xml", other), ("ppt/_rels/presentation.xml.rels", rels), ("ppt/part.xml", content)]),
        3 => ("a.odt", vec![("content.xml", content), ("styles.xml", other)]),
        4 => ("a.ods", vec![("content.xml", content), ("styles.xml", other)]),
        _ => ("a.odp", vec![("content.xml", content), ("META-INF/manifest.xml", other)]),
    };
    let _ = office::preview(name, "", &zip(&parts));
});
