package export

import (
	"archive/zip"
	"bytes"
	"encoding/csv"
	"encoding/xml"
	"fmt"
	"strings"
)

// ParseTableText extracts a 2D cell grid from Markdown pipe tables or TSV/CSV text.
func ParseTableText(text string) [][]string {
	lines := strings.Split(strings.ReplaceAll(text, "\r\n", "\n"), "\n")
	var rows [][]string
	for _, raw := range lines {
		line := strings.TrimSpace(raw)
		if line == "" {
			continue
		}
		// Skip Markdown table separator row like | --- | :---: |
		if strings.Contains(line, "---") && strings.Trim(line, "|-: \t") == "" {
			continue
		}
		var cells []string
		if strings.Contains(line, "|") {
			trimmed := strings.Trim(line, "|")
			for _, part := range strings.Split(trimmed, "|") {
				cells = append(cells, strings.TrimSpace(part))
			}
		} else if strings.Contains(line, "\t") {
			for _, part := range strings.Split(line, "\t") {
				cells = append(cells, strings.TrimSpace(part))
			}
		} else {
			for _, part := range strings.Split(line, ",") {
				cells = append(cells, strings.TrimSpace(part))
			}
		}
		if len(cells) > 0 {
			rows = append(rows, cells)
		}
	}
	return rows
}

// EncodeCSV encodes a 2D table into UTF-8 BOM CSV (Excel-friendly for Chinese text).
func EncodeCSV(rows [][]string) ([]byte, error) {
	var buf bytes.Buffer
	buf.Write([]byte{0xEF, 0xBB, 0xBF})
	w := csv.NewWriter(&buf)
	if err := w.WriteAll(rows); err != nil {
		return nil, err
	}
	return buf.Bytes(), nil
}

// EncodeXLSX creates a valid Excel 2007+ (.xlsx) workbook with inline string cells.
func EncodeXLSX(sheetName string, rows [][]string) ([]byte, error) {
	if strings.TrimSpace(sheetName) == "" {
		sheetName = "Sheet1"
	}
	var buf bytes.Buffer
	zw := zip.NewWriter(&buf)
	add := func(name, content string) error {
		w, err := zw.Create(name)
		if err != nil {
			return err
		}
		_, err = w.Write([]byte(content))
		return err
	}

	const contentTypes = `<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>
  <Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>
</Types>`

	const rootRels = `<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/>
</Relationships>`

	const wbRels = `<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/>
</Relationships>`

	var wb bytes.Buffer
	wb.WriteString(`<?xml version="1.0" encoding="UTF-8" standalone="yes"?><workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="`)
	_ = xml.EscapeText(&wb, []byte(sheetName))
	wb.WriteString(`" sheetId="1" r:id="rId1"/></sheets></workbook>`)

	var sheet strings.Builder
	sheet.WriteString(`<?xml version="1.0" encoding="UTF-8" standalone="yes"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>`)
	for rIdx, row := range rows {
		fmt.Fprintf(&sheet, `<row r="%d">`, rIdx+1)
		for cIdx, val := range row {
			ref := fmt.Sprintf("%s%d", colLetters(cIdx), rIdx+1)
			fmt.Fprintf(&sheet, `<c r="%s" t="inlineStr"><is><t>`, ref)
			_ = xml.EscapeText(&sheet, []byte(val))
			sheet.WriteString(`</t></is></c>`)
		}
		sheet.WriteString(`</row>`)
	}
	sheet.WriteString(`</sheetData></worksheet>`)

	for name, body := range map[string]string{
		"[Content_Types].xml":        contentTypes,
		"_rels/.rels":                rootRels,
		"xl/_rels/workbook.xml.rels": wbRels,
		"xl/workbook.xml":            wb.String(),
		"xl/worksheets/sheet1.xml":   sheet.String(),
	} {
		if err := add(name, body); err != nil {
			return nil, err
		}
	}
	if err := zw.Close(); err != nil {
		return nil, err
	}
	return buf.Bytes(), nil
}

func colLetters(idx int) string {
	var res []byte
	for idx >= 0 {
		res = append([]byte{byte('A' + idx%26)}, res...)
		idx = idx/26 - 1
	}
	return string(res)
}
