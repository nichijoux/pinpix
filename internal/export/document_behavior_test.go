package export

import (
	"archive/zip"
	"bytes"
	"encoding/xml"
	"io"
	"reflect"
	"testing"
)

func readOfficePart(t *testing.T, b []byte, name string, part any) {
	t.Helper()
	z, err := zip.NewReader(bytes.NewReader(b), int64(len(b)))
	if err != nil {
		t.Fatal(err)
	}
	f, err := z.Open(name)
	if err != nil {
		t.Fatal(err)
	}
	defer f.Close()
	data, err := io.ReadAll(f)
	if err != nil {
		t.Fatal(err)
	}
	if err := xml.Unmarshal(data, part); err != nil {
		t.Fatalf("%s: %v", name, err)
	}
}

func TestDOCXHeadingLevelsAndText(t *testing.T) {
	doc, err := EncodeDOCX("报告 & <A>", "# One\r\n## 二 \r\n### 三\n\n  2 < 3 & 4 > 1\t")
	if err != nil {
		t.Fatal(err)
	}
	var parsed struct {
		Paragraphs []struct {
			Text string    `xml:"r>t"`
			Bold *struct{} `xml:"r>rPr>b"`
			Size struct {
				Value int `xml:"val,attr"`
			} `xml:"r>rPr>sz"`
		} `xml:"body>p"`
	}
	readOfficePart(t, doc, "word/document.xml", &parsed)
	want := []string{"报告 & <A>", "One", "二", "三", "", "  2 < 3 & 4 > 1"}
	sizes := []int{32, 30, 26, 24, 22, 22}
	if len(parsed.Paragraphs) != len(want) {
		t.Fatalf("paragraphs: %+v", parsed)
	}
	for i, p := range parsed.Paragraphs {
		if p.Text != want[i] || p.Size.Value != sizes[i] || (p.Bold != nil) != (i < 4) {
			t.Errorf("paragraph %d = %+v", i, p)
		}
	}
}

func TestTableSeparatorsAndCSVQuoting(t *testing.T) {
	text := " | 列 A | 列 B | 列 C |\r\n| :--- | ---: | :---: |\r\n\r\n| 1 | | A,B |\n 2\t x,y\t 3\nfoo,bar, baz\n\"a,b\",c"
	// Input parsing splits on raw commas even inside quotes. Export uses
	// CSV quoting and therefore preserves commas inside a single cell.
	want := [][]string{{"列 A", "列 B", "列 C"}, {"1", "", "A,B"}, {"2", "x,y", "3"}, {"foo", "bar", "baz"}, {`"a`, `b"`, "c"}}
	if got := ParseTableText(text); !reflect.DeepEqual(got, want) {
		t.Fatalf("rows: %#v", got)
	}
	csv, err := EncodeCSV([][]string{{"列", "A,B", `a"b`, "line\nbreak", ""}})
	if err != nil || string(csv) != "\ufeff列,\"A,B\",\"a\"\"b\",\"line\nbreak\",\n" {
		t.Fatalf("CSV=%q %v", csv, err)
	}
}

func TestXLSXInlineStringsAndColumnBoundary(t *testing.T) {
	row := make([]string, 28)
	row[0], row[25], row[26], row[27] = "0012", "<A & B>", "中文", "=1+2"
	for _, name := range []string{"  ", "内容 & A"} {
		buf, err := EncodeXLSX(name, [][]string{row, {"last"}})
		if err != nil {
			t.Fatal(err)
		}
		var book struct {
			Sheet struct {
				Name string `xml:"name,attr"`
			} `xml:"sheets>sheet"`
		}
		readOfficePart(t, buf, "xl/workbook.xml", &book)
		want := name
		if name == "  " {
			want = "Sheet1"
		}
		if book.Sheet.Name != want {
			t.Fatalf("sheet: %q", book.Sheet.Name)
		}
		var sheet struct {
			Cells []struct {
				Ref  string `xml:"r,attr"`
				Type string `xml:"t,attr"`
				Text string `xml:"is>t"`
			} `xml:"sheetData>row>c"`
		}
		readOfficePart(t, buf, "xl/worksheets/sheet1.xml", &sheet)
		if len(sheet.Cells) != 29 {
			t.Fatalf("got %d cells", len(sheet.Cells))
		}
		wantCells := append(row, "last")
		for i, ref := range map[int]string{0: "A1", 1: "B1", 25: "Z1", 26: "AA1", 27: "AB1", 28: "A2"} {
			cell := sheet.Cells[i]
			if cell.Ref != ref || cell.Type != "inlineStr" || cell.Text != wantCells[i] {
				t.Errorf("%s = %+v", ref, cell)
			}
		}
	}
}
