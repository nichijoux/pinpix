use pinpix::documents::*;
use roxmltree::Document;
use std::io::{Cursor, Read};
fn part(data: &[u8], name: &str) -> String {
    let mut zip = zip::ZipArchive::new(Cursor::new(data)).unwrap();
    let mut found = None;
    for i in 0..zip.len() {
        let mut f = zip.by_index(i).unwrap();
        let mut xml = String::new();
        f.read_to_string(&mut xml).unwrap();
        Document::parse(&xml).unwrap();
        if f.name() == name {
            found = Some(xml)
        }
    }
    found.unwrap()
}
#[test]
fn heading_levels_and_document_text() {
    let raw = "# One\r\n## 二 \r\n### 三\n\n  2 < 3 & 4 > 1\t";
    let doc = docx("报告 & <A>", raw).unwrap();
    let content = part(&doc, "word/document.xml");
    let xml = Document::parse(&content).unwrap();
    let paras: Vec<_> = xml
        .descendants()
        .filter(|n| n.tag_name().name() == "p")
        .collect();
    assert_eq!(paras.len(), 6);
    for (i, p) in paras.iter().enumerate() {
        let get = |tag: &str| p.descendants().find(|n| n.tag_name().name() == tag);
        assert_eq!(
            get("t").unwrap().text().unwrap_or_default(),
            ["报告 & <A>", "One", "二", "三", "", "  2 < 3 & 4 > 1"][i]
        );
        assert_eq!(
            get("sz").unwrap().attributes().next().unwrap().value(),
            ["32", "30", "26", "24", "22", "22"][i]
        );
        assert_eq!(get("b").is_some(), i < 4);
    }
    assert_eq!(Format::Markdown.encode(raw).unwrap(), raw.as_bytes());
    assert_eq!(Format::Docx.filename(), "PinPix_Doc.docx");
}
#[test]
fn separators_and_bom_csv() {
    let rows = parse_table(
        " | 列 A | 列 B | 列 C |\r\n| :--- | ---: | :---: |\r\n\r\n| 1 | | A,B |\n 2\t x,y\t 3\nfoo,bar, baz\n\"a,b\",c",
    );
    assert_eq!(
        rows,
        [
            ["列 A", "列 B", "列 C"],
            ["1", "", "A,B"],
            ["2", "x,y", "3"],
            ["foo", "bar", "baz"],
            ["\"a", "b\"", "c"]
        ]
    );
    assert_eq!(
        csv(&[vec!["列", "A,B", "a\"b", "line\nbreak", ""]]),
        "\u{feff}列,\"A,B\",\"a\"\"b\",\"line\nbreak\",\n".as_bytes()
    );
    assert_eq!(Format::Csv.filename(), "PinPix_Table.csv");
}
#[test]
fn spreadsheet_inline_strings_and_column_boundaries() {
    let mut row = vec![""; 28];
    row[0] = "0012";
    row[25] = "<A & B>";
    row[26] = "中文";
    row[27] = "=1+2";
    for name in ["  ", "内容 & A"] {
        let data = xlsx(name, &[row.clone(), vec!["last"]]).unwrap();
        let book = part(&data, "xl/workbook.xml");
        let xml = Document::parse(&book).unwrap();
        let sheet = xml
            .descendants()
            .find(|n| n.tag_name().name() == "sheet")
            .unwrap();
        assert_eq!(
            sheet.attribute("name"),
            Some(if name == "  " { "Sheet1" } else { name })
        );
        let sheet = part(&data, "xl/worksheets/sheet1.xml");
        let xml = Document::parse(&sheet).unwrap();
        let cells: Vec<_> = xml
            .descendants()
            .filter(|n| n.tag_name().name() == "c")
            .collect();
        assert_eq!(cells.len(), 29);
        for (i, r) in [
            (0, "A1"),
            (1, "B1"),
            (25, "Z1"),
            (26, "AA1"),
            (27, "AB1"),
            (28, "A2"),
        ] {
            let cell = cells[i];
            assert_eq!(cell.attribute("r"), Some(r));
            assert_eq!(cell.attribute("t"), Some("inlineStr"));
            let t = cell
                .descendants()
                .find(|n| n.tag_name().name() == "t")
                .unwrap();
            assert_eq!(
                t.text().unwrap_or_default(),
                if i == 28 { "last" } else { row[i] }
            );
        }
    }
}
