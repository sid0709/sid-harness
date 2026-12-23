use crate::work::office::tests::read;

/// The words of a document whose body, styles, numbering and links are these.
fn told(body: &str, styles: &str, numbering: &str, links: &str) -> String {
    read(&[
        ("word/document.xml", &format!("<w:document><w:body>{body}</w:body></w:document>")),
        ("word/styles.xml", &format!("<w:styles>{styles}</w:styles>")),
        ("word/numbering.xml", &format!("<w:numbering>{numbering}</w:numbering>")),
        ("word/_rels/document.xml.rels", &format!("<Relationships>{links}</Relationships>")),
    ])
}

fn paragraph(setting: &str, words: &str) -> String {
    format!("<w:p><w:pPr>{setting}</w:pPr><w:r><w:t>{words}</w:t></w:r></w:p>")
}

fn item(list: u8, level: u8, words: &str) -> String {
    paragraph(&format!("<w:numPr><w:ilvl w:val=\"{level}\"/><w:numId w:val=\"{list}\"/></w:numPr>"), words)
}

fn row(cells: &[&str]) -> String {
    format!("<w:tr>{}</w:tr>", cells.iter().map(|cell| format!("<w:tc><w:tcPr/>{cell}</w:tc>")).collect::<String>())
}

/// Lists of two sorts: numbers with letters under them, and signs. The second list of numbers begins anew at 5.
const LISTS: &str = r#"<w:abstractNum w:abstractNumId="7"><w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="decimal"/><w:lvlText w:val="%1."/></w:lvl>
    <w:lvl w:ilvl="1"><w:start w:val="1"/><w:numFmt w:val="lowerLetter"/><w:lvlText w:val="%1.%2)"/></w:lvl></w:abstractNum>
    <w:abstractNum w:abstractNumId="8"><w:lvl w:ilvl="0"><w:numFmt w:val="bullet"/><w:lvlText w:val="•"/></w:lvl></w:abstractNum>
    <w:abstractNum w:abstractNumId="9"><w:numStyleLink w:val="Steps"/></w:abstractNum>
    <w:abstractNum w:abstractNumId="10"><w:styleLink w:val="Steps"/><w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="upperRoman"/><w:lvlText w:val="Step %1:"/></w:lvl></w:abstractNum>
    <w:num w:numId="1"><w:abstractNumId w:val="7"/></w:num><w:num w:numId="2"><w:abstractNumId w:val="8"/></w:num>
    <w:num w:numId="3"><w:abstractNumId w:val="7"/><w:lvlOverride w:ilvl="0"><w:startOverride w:val="5"/></w:lvlOverride></w:num>
    <w:num w:numId="4"><w:abstractNumId w:val="7"/></w:num><w:num w:numId="5"><w:abstractNumId w:val="9"/></w:num>"#;

#[test]
fn items_have_the_numbers_word_shows() {
    let body = [
        item(1, 0, "one"), item(1, 1, "under it"), item(1, 1, "and it"), item(1, 0, "two"), item(1, 1, "under two"),
        item(2, 0, "a sign"),
        item(4, 0, "of the same sort"),
        item(3, 0, "anew"), item(3, 0, "next"),
        item(5, 0, "by a style"), item(9, 0, "of no list there is"), item(0, 0, "of none"),
    ];
    let said = told(&body.concat(), "", LISTS, "");
    assert_eq!(
        said,
        "1. one\n  1.a) under it\n  1.b) and it\n2. two\n  2.a) under two\n- a sign\n3. of the same sort\n5. anew\n6. next\nStep I: by a style\n- of no list there is\nof none"
    );
}

#[test]
fn a_style_says_what_a_paragraph_is_whatever_its_id_is() {
    let styles = r#"<w:style w:type="paragraph" w:styleId="1"><w:name w:val="heading 1"/></w:style>
        <w:style w:type="paragraph" w:styleId="a5"><w:name w:val="List Bullet"/><w:pPr><w:numPr><w:numId w:val="2"/></w:numPr></w:pPr></w:style>
        <w:style w:type="paragraph" w:styleId="a6"><w:name w:val="Mine"/><w:basedOn w:val="1"/></w:style>
        <w:style w:type="paragraph" w:styleId="a7"><w:name w:val="Part"/><w:pPr><w:outlineLvl w:val="1"/><w:numPr><w:numId w:val="1"/></w:numPr></w:pPr></w:style>
        <w:style w:type="paragraph" w:styleId="a8"><w:name w:val="Turned"/><w:basedOn w:val="a8"/></w:style>"#;
    let of = |style: &str, words: &str| paragraph(&format!("<w:pStyle w:val=\"{style}\"/>"), words);
    let body = [
        of("1", "First"), of("a5", "signed"), of("a6", "Second"), of("a7", "Numbered"), of("a8", "plain"), of("Title", "Name"),
        paragraph("<w:pStyle w:val=\"a5\"/><w:numPr><w:numId w:val=\"0\"/></w:numPr>", "no sign"),
        paragraph("<w:outlineLvl w:val=\"9\"/>", "text"),
        paragraph("<w:outlineLvl w:val=\"2\"/>", "Third"),
        paragraph("<w:pPrChange><w:pPr><w:pStyle w:val=\"1\"/></w:pPr></w:pPrChange>", "was a heading"),
    ];
    assert_eq!(told(&body.concat(), styles, LISTS, ""), "# First\n- signed\n# Second\n## 1. Numbered\nplain\n# Name\nno sign\ntext\n### Third\nwas a heading");
}

#[test]
fn columns_of_a_page_are_read_one_after_another_and_a_table_row_by_row() {
    let words = |words: &str| paragraph("", words);
    let side = [paragraph("<w:pStyle w:val=\"Heading2\"/>", "Skills"), item(2, 0, "Rust"), item(2, 0, "Go")].concat();
    let main = [words("Built a bridge."), words("Kept it standing.")].concat();
    let table = |rows: &[String]| format!("<w:tbl><w:tblPr/>{}</w:tbl>", rows.concat());
    let laid = table(&[row(&[&side, &main])]);
    assert_eq!(told(&laid, "", LISTS, ""), "## Skills\n- Rust\n- Go\nBuilt a bridge.\nKept it standing.");
    let data = table(&[row(&[&words("Tool"), "<w:p/>", &words("Years"), "<w:p/>"]), row(&["<w:p/>", &main, &words("5")]), row(&["<w:p/>", "<w:p/>"])]);
    assert_eq!(told(&data, "", "", ""), "Tool |  | Years\n | Built a bridge. Kept it standing. | 5");
    let long = [words("a"), words("b"), words("c"), words("d")].concat();
    assert_eq!(told(&table(&[row(&[&long, &words("beside")])]), "", "", ""), "a\nb\nc\nd\nbeside");
    // A table in a column of the page, and a box around everything.
    let within = table(&[row(&[&words("x"), &words("1")]), row(&[&words("y"), &words("2")])]);
    let boxed = table(&[row(&[&format!("{}{within}{}", words("Before"), words("After"))])]);
    assert_eq!(told(&boxed, "", "", ""), "Before\nx | 1\ny | 2\nAfter");
    let two = table(&[row(&[&format!("{}{within}<w:p/>", words("Left")), &words("Right")])]);
    assert_eq!(told(&two, "", "", ""), "Left\nx | 1\ny | 2\nRight");
}

#[test]
fn links_say_where_they_lead_unless_their_words_do() {
    let links = r#"<Relationship Id="r1" Type="x/hyperlink" Target="https://example.com/ada?a=1&amp;b=2" TargetMode="External"/>
        <Relationship Id="r2" Type="x/hyperlink" Target="mailto:ada@example.com" TargetMode="External"/>
        <Relationship Id="r3" Type="x/hyperlink" Target="part" TargetMode="Internal"/>
        <Relationship Id="r4" Type="x/image" Target="https://example.com/one.png" TargetMode="External"/>"#;
    let run = |words: &str| format!("<w:r><w:t xml:space=\"preserve\">{words}</w:t></w:r>");
    let link = |id: &str, words: &str| format!("<w:hyperlink r:id=\"{id}\">{}</w:hyperlink>", run(words));
    let order = |order: &str| format!("<w:r><w:fldChar w:fldCharType=\"begin\"/></w:r><w:r><w:instrText> {order} </w:instrText></w:r><w:r><w:fldChar w:fldCharType=\"separate\"/></w:r>");
    let end = "<w:r><w:fldChar w:fldCharType=\"end\"/></w:r>";
    let body = [
        format!("<w:p>{}{}{}</w:p>", run("See "), link("r1", "her page"), run(", or write")),
        format!("<w:p>{}</w:p>", link("r2", "ada@example.com")),
        format!("<w:p><w:hyperlink w:anchor=\"part\">{}</w:hyperlink>{}{}{}</w:p>", run("below"), link("r9", " gone"), link("r3", " a part"), link("r4", " a picture")),
        format!("<w:p>{}{}{end}{}</w:p>", order("HYPERLINK \"https://example.org\""), run("The site"), run(".")),
        format!("<w:p>{}{}{end}</w:p>", order("HYPERLINK \\l \"part\""), run("Part")),
        format!("<w:p>{}{}{end}</w:p>", order("PAGE"), run("3")),
    ];
    assert_eq!(told(&body.concat(), "", "", links), "See her page (https://example.com/ada?a=1&b=2), or write\nada@example.com\nbelow gone a part a picture\nThe site (https://example.org).\nPart\n3");
}

#[test]
fn what_is_no_word_is_not_taken_for_one_and_a_broken_file_is_read_as_far_as_it_goes() {
    let body = "<w:p><w:pPr><w:tabs><w:tab w:val=\"right\" w:pos=\"9000\"/></w:tabs></w:pPr><w:r><w:t>555</w:t><w:noBreakHyphen/><w:t>0142</w:t></w:r><w:r><w:tab/><w:t>2024</w:t></w:r></w:p>\
        <w:p><w:moveFrom><w:r><w:t>moved away</w:t></w:r></w:moveFrom><w:r><w:t>one</w:t><w:br/><w:t>two</w:t></w:r></w:p>";
    assert_eq!(told(body, "", "", ""), "555-0142\t2024\none\ntwo");
    for broken in ["<w:p><w:r><w:t>end", "</w:tc></w:tr></w:tbl><w:p><w:r><w:t>end</w:t>", "<w:tbl><w:tr><w:tc><w:p><w:r><w:t>end</w:t></w:r>", "<w:tc><w:p><w:r><w:t>end</w:t></w:r></w:p></w:tc>", "</w:hyperlink><w:t>end</w:t><w:fldChar w:fldCharType=\"end\"/>"] {
        assert_eq!(told(broken, "", "", ""), "end", "{broken}");
    }
}
