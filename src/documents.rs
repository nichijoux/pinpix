//! Text and Office Open XML exports from the edited AI result.
//! Spreadsheet values are inline text, including leading zeros and '='.
use anyhow::Result;
use std::{
    fmt::Write as _,
    io::{Cursor, Write as _},
};
use zip::{ZipWriter, write::SimpleFileOptions};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Format {
    Markdown,
    Docx,
    Xlsx,
    Csv,
}
impl Format {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Markdown => "md",
            Self::Docx => "docx",
            Self::Xlsx => "xlsx",
            Self::Csv => "csv",
        }
    }
    pub fn filename(self) -> String {
        let name = match self {
            Self::Markdown | Self::Docx => "PinPix_Doc",
            _ => "PinPix_Table",
        };
        format!("{name}.{}", self.extension())
    }
    pub fn encode(self, text: &str) -> Result<Vec<u8>> {
        match self {
            Self::Markdown => Ok(text.as_bytes().to_vec()),
            Self::Docx => docx("PinPix Document", text),
            Self::Xlsx => xlsx("Table", &parse_table(text)),
            Self::Csv => Ok(csv(&parse_table(text))),
        }
    }
}

pub fn parse_table(text: &str) -> Vec<Vec<&str>> {
    text.lines()
        .map(str::trim)
        .filter(|s| {
            !s.is_empty()
                && !(s.contains("---") && s.trim_matches(['|', '-', ':', ' ', '\t']).is_empty())
        })
        .map(|line| {
            let (line, sep) = if line.contains('|') {
                (line.trim_matches('|'), '|')
            } else if line.contains('\t') {
                (line, '\t')
            } else {
                (line, ',')
            };
            line.split(sep).map(str::trim).collect()
        })
        .collect()
}

pub fn csv(rows: &[Vec<&str>]) -> Vec<u8> {
    let mut out = String::from("\u{feff}");
    for row in rows {
        for (i, &value) in row.iter().enumerate() {
            if i != 0 {
                out.push(',')
            }
            if value == r"\."
                || value.contains(['"', ',', '\n', '\r'])
                || value.starts_with(char::is_whitespace)
            {
                out.push('"');
                out.push_str(&value.replace('"', "\"\""));
                out.push('"')
            } else {
                out.push_str(value)
            }
        }
        out.push('\n');
    }
    out.into_bytes()
}
fn xml(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '&' => out.push_str("&amp;"),
            '\'' => out.push_str("&#39;"),
            '"' => out.push_str("&#34;"),
            '\n' => out.push_str("&#xA;"),
            '\r' => out.push_str("&#xD;"),
            '\t' => out.push_str("&#x9;"),
            '\0'..='\u{1f}' | '\u{fffe}' | '\u{ffff}' => out.push('\u{fffd}'),
            _ => out.push(ch),
        }
    }
    out
}
const HEADER: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#;
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const SHEET: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
fn relationships(kind: &str, target: &str) -> String {
    format!(
        r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{REL}/{kind}" Target="{target}"/></Relationships>"#
    )
}
fn archive(main: &str, parts: &[(&str, &str, String)]) -> Result<Vec<u8>> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let mut types = String::from(
        r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/>"#,
    );
    let mut add = |path: &str, data: &str| -> Result<()> {
        zip.start_file(path, SimpleFileOptions::default())?;
        zip.write_all(HEADER.as_bytes())?;
        zip.write_all(data.as_bytes())?;
        Ok(())
    };
    add("_rels/.rels", &relationships("officeDocument", main))?;
    for (name, kind, body) in parts {
        if !kind.is_empty() {
            write!(
                types,
                r#"<Override PartName="/{name}" ContentType="application/vnd.openxmlformats-officedocument.{kind}+xml"/>"#
            )?;
        }
        add(name, body)?;
    }
    types.push_str("</Types>");
    add("[Content_Types].xml", &types)?;
    Ok(zip.finish()?.into_inner())
}

pub fn docx(title: &str, text: &str) -> Result<Vec<u8>> {
    let mut doc = String::from(
        r#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>"#,
    );
    let mut paragraph = |text: &str, size: u8| -> Result<()> {
        let bold = if size == 22 { "" } else { "<w:b/>" };
        write!(
            doc,
            r#"<w:p><w:r><w:rPr>{bold}<w:sz w:val="{size}"/></w:rPr><w:t xml:space="preserve">{}</w:t></w:r></w:p>"#,
            xml(text)
        )?;
        Ok(())
    };
    if !title.trim().is_empty() {
        paragraph(title, 32)?;
    }
    for line in text.replace("\r\n", "\n").split('\n') {
        let line = line.trim_end_matches([' ', '\t']);
        let (s, size) = [("### ", 24), ("## ", 26), ("# ", 30)]
            .into_iter()
            .find_map(|(prefix, size)| line.strip_prefix(prefix).map(|text| (text, size)))
            .unwrap_or((line, 22));
        paragraph(s, size)?;
    }
    doc.push_str("<w:sectPr/></w:body></w:document>");
    archive(
        "word/document.xml",
        &[("word/document.xml", "wordprocessingml.document.main", doc)],
    )
}
fn column(mut n: usize) -> String {
    let mut out = String::new();
    loop {
        out.insert(0, (b'A' + (n % 26) as u8) as char);
        if n < 26 {
            return out;
        }
        n = n / 26 - 1;
    }
}
pub fn xlsx(name: &str, rows: &[Vec<&str>]) -> Result<Vec<u8>> {
    let name = if name.trim().is_empty() {
        "Sheet1"
    } else {
        name
    };
    let book = format!(
        r#"<workbook xmlns="{SHEET}" xmlns:r="{REL}"><sheets><sheet name="{}" sheetId="1" r:id="rId1"/></sheets></workbook>"#,
        xml(name)
    );
    let mut sheet = format!(r#"<worksheet xmlns="{SHEET}"><sheetData>"#);
    for (r, row) in rows.iter().enumerate() {
        let r = r + 1;
        write!(sheet, r#"<row r="{r}">"#)?;
        for (i, &value) in row.iter().enumerate() {
            write!(
                sheet,
                r#"<c r="{}{r}" t="inlineStr"><is><t>{}</t></is></c>"#,
                column(i),
                xml(value)
            )?;
        }
        sheet.push_str("</row>")
    }
    sheet.push_str("</sheetData></worksheet>");
    archive(
        "xl/workbook.xml",
        &[
            ("xl/workbook.xml", "spreadsheetml.sheet.main", book),
            (
                "xl/_rels/workbook.xml.rels",
                "",
                relationships("worksheet", "worksheets/sheet1.xml"),
            ),
            ("xl/worksheets/sheet1.xml", "spreadsheetml.worksheet", sheet),
        ],
    )
}
