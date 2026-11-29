package export

import (
	"archive/zip"
	"bytes"
	"encoding/xml"
	"strings"
)

// EncodeDOCX converts recognized markdown/plain text paragraphs into a valid Microsoft Word (.docx) file.
func EncodeDOCX(title, markdownText string) ([]byte, error) {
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
  <Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>
</Types>`

	const rootRels = `<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/>
</Relationships>`

	var body strings.Builder
	body.WriteString(`<?xml version="1.0" encoding="UTF-8" standalone="yes"?>` + "\n")
	body.WriteString(`<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>`)

	if strings.TrimSpace(title) != "" {
		writeDocxParagraph(&body, title, true, 32)
	}
	for _, rawLine := range strings.Split(strings.ReplaceAll(markdownText, "\r\n", "\n"), "\n") {
		line := strings.TrimRight(rawLine, " \t")
		bold := false
		size := 22
		if strings.HasPrefix(line, "### ") {
			line = strings.TrimPrefix(line, "### ")
			bold, size = true, 24
		} else if strings.HasPrefix(line, "## ") {
			line = strings.TrimPrefix(line, "## ")
			bold, size = true, 26
		} else if strings.HasPrefix(line, "# ") {
			line = strings.TrimPrefix(line, "# ")
			bold, size = true, 30
		}
		writeDocxParagraph(&body, line, bold, size)
	}
	body.WriteString(`<w:sectPr/></w:body></w:document>`)

	if err := add("[Content_Types].xml", contentTypes); err != nil {
		return nil, err
	}
	if err := add("_rels/.rels", rootRels); err != nil {
		return nil, err
	}
	if err := add("word/document.xml", body.String()); err != nil {
		return nil, err
	}
	if err := zw.Close(); err != nil {
		return nil, err
	}
	return buf.Bytes(), nil
}

func writeDocxParagraph(b *strings.Builder, text string, bold bool, halfPts int) {
	b.WriteString(`<w:p><w:r><w:rPr>`)
	if bold {
		b.WriteString(`<w:b/>`)
	}
	b.WriteString(`<w:sz w:val="` + itoa(halfPts) + `"/>`)
	b.WriteString(`</w:rPr><w:t xml:space="preserve">`)
	_ = xml.EscapeText(b, []byte(text))
	b.WriteString(`</w:t></w:r></w:p>`)
}

func itoa(n int) string {
	if n == 0 {
		return "0"
	}
	var digits [16]byte
	i := len(digits)
	neg := n < 0
	if neg {
		n = -n
	}
	for n > 0 {
		i--
		digits[i] = byte('0' + n%10)
		n /= 10
	}
	if neg {
		i--
		digits[i] = '-'
	}
	return string(digits[i:])
}
