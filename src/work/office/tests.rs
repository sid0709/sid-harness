use super::*;
use crate::work::zip::pack;

pub(super) fn read(files: &[(&str, &str)]) -> String {
    let files: Vec<(&str, &[u8])> = files.iter().map(|(name, text)| (*name, text.as_bytes())).collect();
    let bytes = pack(&files);
    let zip = Zip::open(&bytes).unwrap();
    words(&zip, kind(&zip).expect("an office document")).unwrap()
}

#[test]
fn a_word_document_gives_its_header_headings_lists_and_tables_and_no_deleted_words() {
    let said = read(&[
        ("[Content_Types].xml", "<Types/>"),
        ("word/header1.xml", "<w:hdr><w:p><w:r><w:t>Ada Example, ada@example.com</w:t></w:r></w:p></w:hdr>"),
        ("word/header2.xml", "<w:hdr><w:p><w:r><w:t>Ada Example, ada@example.com</w:t></w:r></w:p></w:hdr>"),
        (
            "word/document.xml",
            r#"<w:document><w:body>
            <w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>Work</w:t></w:r></w:p>
            <w:p><w:pPr><w:numPr><w:ilvl w:val="0"/></w:numPr></w:pPr><w:r><w:t xml:space="preserve">Built </w:t></w:r><w:r><w:t>bridges</w:t></w:r><w:del><w:r><w:t>and walls</w:t></w:r></w:del></w:p>
            <w:p><w:r><w:t>2019</w:t></w:r><w:r><w:tab/><w:t>2024</w:t></w:r></w:p>
            <w:tbl><w:tr><w:tc><w:p><w:r><w:t>Tool</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>Years</w:t></w:r></w:p></w:tc></w:tr>
            <w:tr><w:tc><w:p><w:r><w:t>Crane</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>5</w:t></w:r></w:p></w:tc></w:tr></w:tbl>
            <mc:AlternateContent><mc:Choice><w:p><w:r><w:t>In a box</w:t></w:r></w:p></mc:Choice><mc:Fallback><w:p><w:r><w:t>In a box</w:t></w:r></w:p></mc:Fallback></mc:AlternateContent>
            </w:body></w:document>"#,
        ),
        ("word/footnotes.xml", "<w:footnotes><w:footnote><w:p><w:r><w:t>A note.</w:t></w:r></w:p></w:footnote></w:footnotes>"),
    ]);
    assert_eq!(said, "Ada Example, ada@example.com\n\n# Work\n- Built bridges\n2019\t2024\nTool | Years\nCrane | 5\nIn a box\n\nA note.");
}

#[test]
fn a_workbook_gives_each_sheet_with_its_rows_dates_words_and_what_formulas_came_to() {
    let said = read(&[
        ("xl/workbook.xml", r#"<workbook><sheets><sheet name="Costs" sheetId="1" r:id="rId1"/><sheet name="Old" sheetId="2" state="hidden" r:id="rId2"/></sheets></workbook>"#),
        ("xl/_rels/workbook.xml.rels", r#"<Relationships><Relationship Id="rId1" Target="worksheets/sheet1.xml"/><Relationship Id="rId2" Target="/xl/worksheets/sheet2.xml"/></Relationships>"#),
        ("xl/sharedStrings.xml", "<sst><si><t>Item</t></si><si><r><t>Pa</t></r><r><t>per</t></r></si><si><t>東京</t><rPh><t>トウキョウ</t></rPh></si></sst>"),
        ("xl/styles.xml", r#"<styleSheet><numFmts><numFmt numFmtId="164" formatCode="yyyy-mm-dd"/></numFmts><cellStyleXfs><xf numFmtId="14"/></cellStyleXfs><cellXfs><xf numFmtId="0"/><xf numFmtId="164"/><xf numFmtId="4"/></cellXfs></styleSheet>"#),
        (
            "xl/worksheets/sheet1.xml",
            r#"<worksheet><sheetData><row r="1"><c r="A1" t="s"><v>0</v></c><c r="C1" t="inlineStr"><is><t>Bought  on</t></is></c></row>
            <row r="2"><c r="A2"/></row>
            <row r="4"><c r="A4" t="s"><v>1</v></c><c r="B4" s="2"><f>1+2</f><v>3.0000000000000004</v></c><c r="C4" s="1"><v>45658</v></c><c r="D4" t="b"><v>1</v></c><c r="E4" t="s"><v>2</v></c></row></sheetData></worksheet>"#,
        ),
        ("xl/worksheets/sheet2.xml", "<worksheet><sheetData/></worksheet>"),
    ]);
    assert_eq!(said, "## Sheet \"Costs\"\n1: Item |  | Bought on\n4: Paper | 3 | 2025-01-01 | TRUE | 東京\n\n## Sheet \"Old\" (hidden)\n(empty)");
}

#[test]
fn slides_come_in_the_order_they_are_shown_with_their_notes() {
    let said = read(&[
        ("ppt/presentation.xml", r#"<p:presentation><p:sldIdLst><p:sldId id="256" r:id="rId9"/><p:sldId id="257" r:id="rId3"/></p:sldIdLst></p:presentation>"#),
        ("ppt/_rels/presentation.xml.rels", r#"<Relationships><Relationship Id="rId3" Target="slides/slide1.xml"/><Relationship Id="rId9" Target="slides/slide2.xml"/></Relationships>"#),
        ("ppt/slides/slide1.xml", "<p:sld><a:p><a:r><a:t>Second</a:t></a:r></a:p></p:sld>"),
        ("ppt/slides/slide2.xml", r#"<p:sld><p:cNvPr id="4" descr="A red kite"/><a:p><a:r><a:t>First</a:t></a:r></a:p></p:sld>"#),
        ("ppt/slides/_rels/slide2.xml.rels", r#"<Relationships><Relationship Id="rId1" Target="../notesSlides/notesSlide1.xml"/></Relationships>"#),
        ("ppt/notesSlides/notesSlide1.xml", "<p:notes><a:p><a:r><a:t>Say hello.</a:t></a:r></a:p><a:p><a:fld><a:t>1</a:t></a:fld></a:p></p:notes>"),
    ]);
    assert_eq!(said, "## Slide 1\n[picture: A red kite]\nFirst\nNotes: Say hello.\n\n## Slide 2\nSecond");
}

#[test]
fn an_opendocument_and_an_e_book_are_read_too() {
    let text = read(&[
        ("mimetype", "application/vnd.oasis.opendocument.text"),
        (
            "content.xml",
            r#"<office:document-content><office:body><office:text><text:h text:outline-level="2">Plan</text:h><text:p>One<text:s/>line<text:tab/>more</text:p>
            <text:list><text:list-item><text:p>an item</text:p></text:list-item></text:list>
            <table:table table:name="T1"><table:table-row><table:table-cell><text:p>a</text:p></table:table-cell><table:table-cell><text:p>b</text:p></table:table-cell><table:table-cell table:number-columns-repeated="900"/></table:table-row></table:table></office:text></office:body></office:document-content>"#,
        ),
    ]);
    assert_eq!(text, "## Plan\nOne line\tmore\n- an item\n## T1\na | b");
    let book = read(&[
        ("META-INF/container.xml", r#"<container><rootfiles><rootfile full-path="OPS/book.opf"/></rootfiles></container>"#),
        ("OPS/book.opf", r#"<package><manifest><item id="b" href="two.xhtml"/><item id="a" href="text/one.xhtml"/></manifest><spine><itemref idref="a"/><itemref idref="b"/></spine></package>"#),
        ("OPS/text/one.xhtml", "<html><body><h1>One</h1><p>It began.</p></body></html>"),
        ("OPS/two.xhtml", "<html><body><h1>Two</h1><p>It ended.</p></body></html>"),
    ]);
    assert_eq!(book, "# One\nIt began.\n\n# Two\nIt ended.");
}

#[test]
fn an_archive_that_is_no_document_is_none() {
    let bytes = pack(&[("a.txt", b"x"), ("content.xml", b"<a/>")]);
    assert_eq!(kind(&Zip::open(&bytes).unwrap()), None);
    assert_eq!(inside("ppt/slides", "../notes/n1.xml"), "ppt/notes/n1.xml");
    assert_eq!(inside("xl", "/xl/a.xml"), "xl/a.xml");
}
