//! Takes the notes of a group out of the app, as plain text or as a Word document.

use chrono::NaiveDate;
use rfd::FileDialog;
use std::error::Error;
use std::fs;
use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

pub struct Contents {
    pub title: String,
    pub notes: Vec<Written>,
}

pub struct Written {
    pub text: String,
    /// The day it was written.
    pub date: NaiveDate,
    pub done: bool,
}

impl Written {
    fn heading(&self) -> String {
        let done = if self.done { ", done" } else { "" };
        format!("{}{done}", self.date.format("%-d %B %Y"))
    }
}

/// The dialog that asks for a file. Word comes first, because it keeps how done notes look.
pub fn dialog(title: &str) -> FileDialog {
    FileDialog::new()
        .set_title("Export notes")
        .add_filter("Word document", &["docx"])
        .add_filter("Text file", &["txt"])
        .set_file_name(format!("{}.docx", file_name(title)))
}

/// A title without the characters that Windows doesn't allow in the name of a file.
fn file_name(title: &str) -> String {
    let allowed = |character: &char| !character.is_control() && !r#"<>:"/\|?*"#.contains(*character);
    let name: String = title.chars().filter(allowed).collect();
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    let name = name.trim_matches(['.', ' ']);
    if name.is_empty() { "Notes".to_string() } else { name.to_string() }
}

impl Contents {
    pub fn text(&self) -> String {
        let mut text = self.title.clone();
        for note in &self.notes {
            text += &format!("\n\n[{}]\n{}", note.heading(), note.text.trim());
        }
        text + "\n"
    }

    /// Saves in the format that the file's name asks for, and returns that name. Anything but text
    /// becomes a Word document.
    pub fn save(&self, chosen: &Path) -> Result<String, Box<dyn Error>> {
        let is = |kind: &str| {
            chosen.extension().is_some_and(|extension| extension.eq_ignore_ascii_case(kind))
        };
        let mut file = PathBuf::from(chosen);
        if is("txt") {
            // The mark at the start tells every program that letters such as ğ and ş are in UTF-8.
            let text = format!("\u{feff}{}", self.text());
            fs::write(&file, text.replace("\r\n", "\n").replace('\n', "\r\n"))?;
        } else {
            if !is("docx") {
                file.as_mut_os_string().push(".docx");
            }
            fs::write(&file, self.document()?)?;
        }
        Ok(file.file_name().unwrap_or_default().to_string_lossy().into_owned())
    }

    /// A Word document, which is a few small files in a zip.
    fn document(&self) -> Result<Vec<u8>, Box<dyn Error>> {
        let mut body = paragraph("Heading1", "", &self.title);
        for note in &self.notes {
            body += &paragraph("NoteDate", "", &note.heading());
            let look = if note.done { r#"<w:strike/><w:color w:val="7F7F7F"/>"# } else { "" };
            for line in note.text.trim().lines() {
                body += &paragraph("Normal", look, line);
            }
        }
        let document = format!(
            r#"{XML}<w:document xmlns:w="{WORD}"><w:body>{body}<w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="708" w:footer="708" w:gutter="0"/></w:sectPr></w:body></w:document>"#
        );
        let styles = format!(r#"{XML}<w:styles xmlns:w="{WORD}">{STYLES}</w:styles>"#);
        let types = format!("{XML}{TYPES}");
        let links = format!(
            r#"{XML}<Relationships xmlns="{LINKS}"><Relationship Id="rId1" Type="{OFFICE}/officeDocument" Target="word/document.xml"/></Relationships>"#
        );
        let document_links = format!(
            r#"{XML}<Relationships xmlns="{LINKS}"><Relationship Id="rId1" Type="{OFFICE}/styles" Target="styles.xml"/></Relationships>"#
        );

        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
        for (name, content) in [
            ("[Content_Types].xml", &types),
            ("_rels/.rels", &links),
            ("word/document.xml", &document),
            ("word/styles.xml", &styles),
            ("word/_rels/document.xml.rels", &document_links),
        ] {
            zip.start_file(name, options)?;
            zip.write_all(content.as_bytes())?;
        }
        Ok(zip.finish()?.into_inner())
    }
}

const XML: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#;
const WORD: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const LINKS: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
const OFFICE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const TYPES: &str = r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/><Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/></Types>"#;
/// The title is a real heading, so that Word and other programs know it as one.
const STYLES: &str = r#"<w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii="Segoe UI" w:hAnsi="Segoe UI" w:eastAsia="Segoe UI" w:cs="Segoe UI"/><w:sz w:val="22"/></w:rPr></w:rPrDefault><w:pPrDefault><w:pPr><w:spacing w:after="0" w:line="276" w:lineRule="auto"/></w:pPr></w:pPrDefault></w:docDefaults><w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/></w:style><w:style w:type="paragraph" w:styleId="Heading1"><w:name w:val="heading 1"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:pPr><w:keepNext/><w:outlineLvl w:val="0"/></w:pPr><w:rPr><w:b/><w:sz w:val="36"/></w:rPr></w:style><w:style w:type="paragraph" w:customStyle="1" w:styleId="NoteDate"><w:name w:val="Note date"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:pPr><w:keepNext/><w:spacing w:before="280"/></w:pPr><w:rPr><w:color w:val="6B6B6B"/><w:sz w:val="18"/></w:rPr></w:style>"#;

fn paragraph(style: &str, look: &str, text: &str) -> String {
    let text = escape(text).replace('\t', r#"</w:t><w:tab/><w:t xml:space="preserve">"#);
    format!(
        r#"<w:p><w:pPr><w:pStyle w:val="{style}"/></w:pPr><w:r><w:rPr>{look}</w:rPr><w:t xml:space="preserve">{text}</w:t></w:r></w:p>"#
    )
}

/// Without the characters that would make Word refuse the document.
fn escape(text: &str) -> String {
    text.chars()
        .filter(|character| {
            *character == '\t' || !character.is_control() && !matches!(character, '\u{fffe}' | '\u{ffff}')
        })
        .collect::<String>()
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;
    use zip::ZipArchive;

    type TestResult = Result<(), Box<dyn Error>>;

    fn contents() -> Contents {
        let day = |day| NaiveDate::from_ymd_opt(2026, 12, day).unwrap();
        let note = |text: &str, date, done| Written { text: text.into(), date, done };
        Contents {
            title: "Alışveriş & \"more\"".into(),
            notes: vec![
                note("Şeker, çay\n\n☐ milk\n☑ 2 < 3 & \tbread", day(3), false),
                note("  finished\u{b} \u{1f600}\n", day(28), true),
            ],
        }
    }

    fn part(document: &[u8], name: &str) -> Result<String, Box<dyn Error>> {
        let mut text = String::new();
        ZipArchive::new(Cursor::new(document))?.by_name(name)?.read_to_string(&mut text)?;
        Ok(text)
    }

    fn empty_folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("notecluster-export-{name}"));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    #[test]
    fn text_has_the_title_and_every_note_with_its_date() {
        assert_eq!(
            contents().text(),
            "Alışveriş & \"more\"\n\n[3 December 2026]\nŞeker, çay\n\n☐ milk\n☑ 2 < 3 & \tbread\n\n\
             [28 December 2026, done]\nfinished\u{b} \u{1f600}\n"
        );
        let nothing = Contents { title: "Empty".into(), notes: Vec::new() };
        assert_eq!(nothing.text(), "Empty\n");
    }

    #[test]
    fn a_word_document_has_the_same_and_marks_what_is_done() -> TestResult {
        let document = contents().document()?;
        let body = part(&document, "word/document.xml")?;
        assert!(body.contains(r#"<w:pStyle w:val="Heading1"/></w:pPr><w:r><w:rPr></w:rPr><w:t xml:space="preserve">Alışveriş &amp; "more"</w:t>"#));
        for line in ["Şeker, çay", "☐ milk", "3 December 2026", "28 December 2026, done"] {
            assert!(body.contains(&format!(">{line}</w:t>")), "{line}");
        }
        assert!(body.contains(r#">☑ 2 &lt; 3 &amp; </w:t><w:tab/><w:t xml:space="preserve">bread<"#));
        // Only the note that is done is struck through, and the character Word refuses is gone.
        assert_eq!(body.matches("<w:strike/>").count(), 1);
        assert!(body.contains(r#"<w:strike/><w:color w:val="7F7F7F"/></w:rPr><w:t xml:space="preserve">finished 😀<"#));
        for name in ["[Content_Types].xml", "_rels/.rels", "word/styles.xml", "word/_rels/document.xml.rels"] {
            assert!(part(&document, name)?.starts_with("<?xml"), "{name}");
        }
        Ok(())
    }

    #[test]
    fn the_name_of_the_file_says_what_it_becomes() -> TestResult {
        let folder = empty_folder("kinds");
        for (chosen, saved) in [
            ("a.txt", "a.txt"),
            ("b.TXT", "b.TXT"),
            ("c.docx", "c.docx"),
            ("d", "d.docx"),
            ("version 1.2", "version 1.2.docx"),
        ] {
            assert_eq!(contents().save(&folder.join(chosen))?, saved);
            let bytes = fs::read(folder.join(saved))?;
            if saved.to_lowercase().ends_with("txt") {
                let text = String::from_utf8(bytes)?;
                assert!(text.starts_with("\u{feff}Alışveriş"));
                assert_eq!(text.matches('\n').count(), text.matches("\r\n").count());
            } else {
                assert!(part(&bytes, "word/document.xml")?.contains("Şeker"));
            }
        }
        assert!(contents().save(&folder.join("missing").join("a.txt")).is_err());
        // For looking at it in a word processor.
        if let Some(copy) = std::env::var_os("NOTECLUSTER_EXPORTED") {
            fs::copy(folder.join("c.docx"), copy)?;
        }
        fs::remove_dir_all(&folder)?;
        Ok(())
    }

    #[test]
    fn titles_become_names_that_windows_allows() {
        for (title, name) in [
            ("Study, hello", "Study, hello"),
            ("Bütçe: 2026/27?", "Bütçe 202627"),
            ("a <b> | \"c\" * \\ d", "a b c d"),
            ("...", "Notes"),
            ("", "Notes"),
            ("Trip etc.", "Trip etc"),
        ] {
            assert_eq!(file_name(title), name);
        }
    }
}
