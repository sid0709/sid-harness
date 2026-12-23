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
        ("word/endnotes.xml", "<w:endnotes><w:endnote><w:p><w:r><w:t>A last note.</w:t></w:r></w:p></w:endnote></w:endnotes>"),
    ]);
    assert_eq!(said, "Ada Example, ada@example.com\n\n# Work\n- Built bridges\n2019\t2024\nTool | Years\nCrane | 5\nIn a box\n\nA note.\n\nA last note.");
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
fn a_sheet_that_leaves_out_what_goes_without_saying_is_read_as_it_is_shown() {
    let book = |settings: &str| format!(r#"<workbook>{settings}<sheets><sheet name="A" sheetId="1" r:id="rId1"/></sheets></workbook>"#);
    let said = |settings: &str, rows: &str| {
        read(&[
            ("xl/workbook.xml", &book(settings)),
            ("xl/_rels/workbook.xml.rels", r#"<Relationships><Relationship Id="rId1" Target="worksheets/sheet1.xml"/></Relationships>"#),
            // The formats that every file has are named by their numbers alone: 14 is a date, 46 a time.
            ("xl/styles.xml", r#"<styleSheet><cellXfs><xf numFmtId="0"/><xf numFmtId="14"/><xf numFmtId="46"/></cellXfs></styleSheet>"#),
            ("xl/worksheets/sheet1.xml", &format!("<worksheet><sheetData>{rows}</sheetData></worksheet>")),
        ])
    };
    // Rows and cells that do not say where they stand come one after another.
    let plain = r#"<row><c><v>1</v></c><c><v>2</v></c></row><row r="5"><c r="B5"><v>3</v></c><c><v>4</v></c></row><row><c><v>5</v></c></row>"#;
    assert_eq!(said("", plain), "## Sheet \"A\"\n1: 1 | 2\n5:  | 3 | 4\n6: 5");
    // What a formula came to: words, which may look like a number, a fault, a day written out.
    let formulas = r#"<row r="1"><c r="A1" t="str"><f>B1&amp;"x"</f><v>so</v></c><c r="B1" t="e"><v>#DIV/0!</v></c><c r="C1" t="d"><v>2026-01-05</v></c><c r="D1" t="str"><v>007</v></c></row>"#;
    assert_eq!(said("", formulas), "## Sheet \"A\"\n1: so | #DIV/0! | 2026-01-05 | 007");
    let days = r#"<row r="1"><c r="A1" s="1"><v>44196</v></c><c r="B1" s="2"><v>0.5</v></c><c r="C1" s="0"><v>44196</v></c><c r="ZZZ1"><v>9</v></c></row>"#;
    assert_eq!(said("", days), "## Sheet \"A\"\n1: 2020-12-31 | 12:00 | 44196");
    // A file made on an old Mac counts its days from 1904.
    assert_eq!(said("<workbookPr date1904=\"1\"/>", days), "## Sheet \"A\"\n1: 2025-01-01 | 1904-01-01 12:00 | 44196");
}

#[test]
fn slides_that_say_no_order_come_by_their_numbers_and_their_tables_row_by_row() {
    let slide = |words: &str| format!("<p:sld><a:p><a:r><a:t>{words}</a:t></a:r></a:p></p:sld>");
    let table = "<p:sld><a:tbl><a:tr><a:tc><a:txBody><a:p><a:r><a:t>Tea</a:t></a:r></a:p></a:txBody></a:tc><a:tc><a:txBody><a:p><a:r><a:t>3</a:t></a:r></a:p></a:txBody></a:tc></a:tr><a:tr><a:tc><a:p><a:r><a:t>Cake</a:t></a:r></a:p></a:tc><a:tc><a:p><a:r><a:t>4</a:t></a:r></a:p></a:tc></a:tr></a:tbl></p:sld>";
    let said = read(&[
        ("ppt/presentation.xml", "<p:presentation/>"),
        ("ppt/slides/slide10.xml", &slide("Tenth")),
        ("ppt/slides/slide2.xml", table),
        ("ppt/slides/slide1.xml", &slide("First")),
        ("ppt/slides/_rels/slide1.xml.rels", "<Relationships/>"),
    ]);
    assert_eq!(said, "## Slide 1\nFirst\n\n## Slide 2\nTea | 3\nCake | 4\n\n## Slide 3\nTenth");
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
    let slides = r#"<office:document-content><office:body><office:presentation><draw:page draw:name="page1"><draw:frame><text:p>Hello<text:line-break/>again</text:p></draw:frame></draw:page>
        <draw:page draw:name="page2"><text:p>Bye</text:p></draw:page></office:presentation></office:body></office:document-content>"#;
    assert_eq!(read(&[("mimetype", "application/vnd.oasis.opendocument.presentation"), ("content.xml", slides)]), "## Slide 1\nHello\nagain\n## Slide 2\nBye");
    // A table in a cell of the table a page is laid out with: the names the program gave them say nothing where they stand.
    let cell = |words: &str| format!("<table:table-cell>{words}</table:table-cell>");
    let within = format!("<table:table table:name=\"Table2\"><table:table-row>{}{}</table:table-row></table:table>", cell("<text:p>x</text:p>"), cell("<text:p>1</text:p>"));
    let laid = format!("<office:document-content><table:table table:name=\"Page\"><table:table-row>{}{}</table:table-row></table:table></office:document-content>", cell(&within), cell("<text:p>beside</text:p>"));
    assert_eq!(read(&[("mimetype", "application/vnd.oasis.opendocument.text"), ("content.xml", &laid)]), "## Page\nx | 1\nbeside");
    let book = read(&[
        ("META-INF/container.xml", r#"<container><rootfiles><rootfile full-path="OPS/book.opf"/></rootfiles></container>"#),
        ("OPS/book.opf", r#"<package><manifest><item id="b" href="two.xhtml"/><item id="a" href="text/one.xhtml"/></manifest><spine><itemref idref="a"/><itemref idref="b"/></spine></package>"#),
        ("OPS/text/one.xhtml", "<html><body><h1>One</h1><p>It began.</p></body></html>"),
        ("OPS/two.xhtml", "<html><body><h1>Two</h1><p>It ended.</p></body></html>"),
    ]);
    assert_eq!(book, "# One\nIt began.\n\n# Two\nIt ended.");
}

#[test]
fn cells_and_rows_written_once_for_many_stand_where_they_stood() {
    let cell = |repeated: &str, words: &str| {
        let repeated = if repeated.is_empty() { String::new() } else { format!(" table:number-columns-repeated=\"{repeated}\"") };
        if words.is_empty() { format!("<table:table-cell{repeated}/>") } else { format!("<table:table-cell{repeated}><text:p>{words}</text:p></table:table-cell>") }
    };
    let rows = [
        format!("<table:table-row>{}{}{}{}</table:table-row>", cell("", "Day"), cell("2", "Shop"), cell("3", ""), cell("", "Sum")),
        // A cell that is under a wide one has its place too.
        format!("<table:table-row table:number-rows-repeated=\"2\">{}<table:covered-table-cell/>{}{}</table:table-row>", cell("", "Mon"), cell("", "4"), cell("16380", "")),
        format!("<table:table-row table:number-rows-repeated=\"3\">{}</table:table-row>", cell("16384", "")),
        format!("<table:table-row>{}</table:table-row>", cell("", "Tue")),
        format!("<table:table-row table:number-rows-repeated=\"1048000\">{}</table:table-row>", cell("16384", "")),
    ];
    let content = format!("<office:document-content><office:body><office:spreadsheet><table:table table:name=\"Hours\">{}</table:table></office:spreadsheet></office:body></office:document-content>", rows.concat());
    let said = read(&[("mimetype", "application/vnd.oasis.opendocument.spreadsheet"), ("content.xml", &content)]);
    assert_eq!(said, "## Hours\nDay | Shop | Shop |  |  |  | Sum\nMon |  | 4\nMon |  | 4\nTue");
    // One row for a whole sheet is not written out: how often it stands there is said.
    let many = "<office:document-content><table:table table:name=\"All\"><table:table-row table:number-rows-repeated=\"70000\"><table:table-cell><text:p>0</text:p></table:table-cell></table:table-row></table:table></office:document-content>";
    assert_eq!(read(&[("mimetype", "application/vnd.oasis.opendocument.spreadsheet"), ("content.xml", many)]), "## All\n0\n(this row stands there 70000 times)");
}

#[test]
fn what_was_taken_out_of_an_opendocument_text_is_not_read() {
    let content = "<office:document-content><office:body><office:text><text:tracked-changes><text:changed-region><text:deletion><text:p>Old price: 9</text:p></text:deletion></text:changed-region></text:tracked-changes><text:p>Price: 7</text:p></office:text></office:body></office:document-content>";
    assert_eq!(read(&[("mimetype", "application/vnd.oasis.opendocument.text"), ("content.xml", content)]), "Price: 7");
}

#[test]
fn the_main_part_of_a_document_is_the_one_the_archive_names() {
    // Some programs call it `document2.xml`, and any may.
    let top = |target: &str| format!(r#"<Relationships><Relationship Id="rId9" Type="http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties" Target="docProps/core.xml"/><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="{target}"/></Relationships>"#);
    let word = read(&[
        ("_rels/.rels", &top("/word/document2.xml")),
        ("word/document2.xml", r#"<w:document><w:body><w:p><w:hyperlink r:id="rId4"><w:r><w:t>Our shop</w:t></w:r></w:hyperlink></w:p></w:body></w:document>"#),
        ("word/_rels/document2.xml.rels", r#"<Relationships><Relationship Id="rId4" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink" Target="https://shop.example/" TargetMode="External"/></Relationships>"#),
    ]);
    assert_eq!(word, "Our shop (https://shop.example/)");
    let book = read(&[
        ("_rels/.rels", &top("xl/workbook2.xml")),
        ("xl/workbook2.xml", r#"<workbook><sheets><sheet name="Costs" sheetId="1" r:id="rId1"/></sheets></workbook>"#),
        ("xl/_rels/workbook2.xml.rels", r#"<Relationships><Relationship Id="rId1" Target="worksheets/sheet1.xml"/></Relationships>"#),
        ("xl/worksheets/sheet1.xml", r#"<worksheet><sheetData><row r="1"><c r="A1"><v>5</v></c></row></sheetData></worksheet>"#),
    ]);
    assert_eq!(book, "## Sheet \"Costs\"\n1: 5");
    let slides = read(&[
        ("_rels/.rels", &top("ppt/presentation2.xml")),
        ("ppt/presentation2.xml", r#"<p:presentation><p:sldIdLst><p:sldId id="256" r:id="rId9"/></p:sldIdLst></p:presentation>"#),
        ("ppt/_rels/presentation2.xml.rels", r#"<Relationships><Relationship Id="rId9" Target="slides/slide7.xml"/></Relationships>"#),
        ("ppt/slides/slide7.xml", "<p:sld><a:p><a:r><a:t>First</a:t></a:r></a:p></p:sld>"),
    ]);
    assert_eq!(slides, "## Slide 1\nFirst");
}

#[test]
fn an_archive_that_is_no_document_is_none() {
    let bytes = pack(&[("a.txt", b"x"), ("content.xml", b"<a/>")]);
    assert_eq!(kind(&Zip::open(&bytes).unwrap()), None);
    // Excel's other way of keeping a workbook has no XML in it: it is not taken for one that can be read.
    let top = r#"<Relationships><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.bin"/></Relationships>"#;
    let bytes = pack(&[("_rels/.rels", top.as_bytes()), ("xl/workbook.bin", b"\x83\x01")]);
    assert_eq!(kind(&Zip::open(&bytes).unwrap()), None);
    assert_eq!(inside("ppt/slides", "../notes/n1.xml"), "ppt/notes/n1.xml");
    assert_eq!(inside("xl", "/xl/a.xml"), "xl/a.xml");
}
