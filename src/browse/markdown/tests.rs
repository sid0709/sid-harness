use super::*;

#[test]
fn a_record_is_written_as_the_editor_s_own_blocks() {
    let written = written(
        "# 作業 完了\n\n## 1. 要約\n- 結果: **完了**\n- 開始: 09:56\n\n| 機種 | 価格 |\n| --- | ---: |\n| Neo | ¥190,000 |\n| Air | ¥290,000 |\n\n> 確認済み\n\n---\n1. 一つ目\n2. 二つ目",
    );
    assert_eq!(
        written.html,
        "<h1>作業 完了</h1><h2>1. 要約</h2><ul><li>結果: <strong>完了</strong></li><li>開始: 09:56</li></ul>\
         <table><tbody><tr><th>機種</th><th>価格</th></tr><tr><td>Neo</td><td>¥190,000</td></tr><tr><td>Air</td><td>¥290,000</td></tr></tbody></table>\
         <blockquote><p>確認済み</p></blockquote><hr><ol><li>一つ目</li><li>二つ目</li></ol>"
    );
    assert_eq!(
        written.pieces,
        [
            "作業 完了",
            "1. 要約",
            "結果: 完了",
            "開始: 09:56",
            "確認済み",
            "一つ目",
            "二つ目"
        ]
    );
    assert_eq!(
        written.tables,
        [vec![
            vec!["機種", "価格"],
            vec!["Neo", "¥190,000"],
            vec!["Air", "¥290,000"]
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

#[test]
fn lines_that_are_paragraphs_are_set_apart_and_lists_tables_and_code_stay_together() {
    assert_eq!(
        spaced("# Title\nOne\nTwo\n- a\n  - b\nAfter\n| x | y |\n|---|---|\n| 1 | 2 |\nEnd\n> q\n> r\n```\ncode\n\nmore\n```\nLast"),
        "# Title\n\nOne\n\nTwo\n\n- a\n  - b\n\nAfter\n\n| x | y |\n|---|---|\n| 1 | 2 |\n\nEnd\n\n> q\n> r\n\n```\ncode\n\nmore\n```\n\nLast\n"
    );
    assert_eq!(spaced("One\n\nTwo"), "One\n\nTwo\n", "what is apart already stays as it is");
}
