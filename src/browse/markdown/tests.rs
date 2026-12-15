use super::*;

#[test]
fn a_record_is_written_as_the_editor_s_own_blocks() {
    let written = written(
        "# 작업 완료\n\n## 1. 요약\n- 결과: **완료**\n- 시작: 09:56\n\n| 모델 | 가격 |\n| --- | ---: |\n| Neo | ₩1,190,000 |\n| Air | ₩2,190,000 |\n\n> 확인함\n\n---\n1. 첫째\n2. 둘째",
    );
    assert_eq!(
        written.html,
        "<h1>작업 완료</h1><h2>1. 요약</h2><ul><li>결과: <strong>완료</strong></li><li>시작: 09:56</li></ul>\
         <table><tbody><tr><th>모델</th><th>가격</th></tr><tr><td>Neo</td><td>₩1,190,000</td></tr><tr><td>Air</td><td>₩2,190,000</td></tr></tbody></table>\
         <blockquote><p>확인함</p></blockquote><hr><ol><li>첫째</li><li>둘째</li></ol>"
    );
    assert_eq!(
        written.pieces,
        [
            "작업 완료",
            "1. 요약",
            "결과: 완료",
            "시작: 09:56",
            "확인함",
            "첫째",
            "둘째"
        ]
    );
    assert_eq!(
        written.tables,
        [vec![
            vec!["모델", "가격"],
            vec!["Neo", "₩1,190,000"],
            vec!["Air", "₩2,190,000"]
        ]]
    );
}

#[test]
fn a_deeper_item_is_a_list_inside_the_item_before_it() {
    let written = written("- one\n  - one a\n  - one b\n- two\n1. three");
    assert_eq!(
        written.html,
        "<ul><li>one<ul><li>one a</li><li>one b</li></ul></li><li>two</li></ul><ol><li>three</li></ol>"
    );
    assert_eq!(written.pieces, ["one", "one a", "one b", "two", "three"]);
}

#[test]
fn within_a_line_bold_italic_code_and_links_are_marked_and_their_words_kept() {
    let written = written(
        "**bold** and *it* and _it_ and `x < y` and [Apple](https://www.apple.com/kr/mac/) and <https://a.example/b> and https://c.example/d.",
    );
    assert_eq!(
        written.html,
        "<p><strong>bold</strong> and <em>it</em> and <em>it</em> and <code>x &lt; y</code> and \
         <a href=\"https://www.apple.com/kr/mac/\">Apple</a> and <a href=\"https://a.example/b\">https://a.example/b</a> and \
         <a href=\"https://c.example/d\">https://c.example/d</a>.</p>"
    );
    assert_eq!(
        written.pieces,
        ["bold and it and it and x < y and Apple and https://a.example/b and https://c.example/d."]
    );
}

#[test]
fn what_is_not_markdown_stays_as_written() {
    // A word with underscores, a lone star, and a link to what is not a web page.
    let written = written("snake_case_name costs 5 * 3 and [run](javascript:alert(1)) here");
    assert_eq!(
        written.html,
        "<p>snake_case_name costs 5 * 3 and run here</p>"
    );
    // HTML in the text reaches the page as words.
    let written = super::written("<script>alert('x')</script> & <b>bold</b>");
    assert_eq!(
        written.html,
        "<p>&lt;script&gt;alert(&#39;x&#39;)&lt;/script&gt; &amp; &lt;b&gt;bold&lt;/b&gt;</p>"
    );
    assert_eq!(
        written.pieces,
        ["<script>alert('x')</script> & <b>bold</b>"]
    );
}

#[test]
fn code_a_divider_and_a_pipe_inside_a_cell_are_kept() {
    let written = written("```\nfn main() {}\n```\n***\n| a \\| b | c |\n|---|---|\n| 1 | 2 |");
    assert_eq!(
        written.html,
        "<pre><code>fn main() {}</code></pre><hr><table><tbody><tr><th>a | b</th><th>c</th></tr><tr><td>1</td><td>2</td></tr></tbody></table>"
    );
    assert_eq!(written.tables, [vec![vec!["a | b", "c"], vec!["1", "2"]]]);
    // A line of pipes with no line of dashes under it is a paragraph.
    assert_eq!(
        super::written("| not | a table |").html,
        "<p>| not | a table |</p>"
    );
}
