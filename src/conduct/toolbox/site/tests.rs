use serde_json::json;

use super::*;

#[test]
fn a_call_is_made_of_its_arguments_and_a_read_keeps_to_get_and_head() {
    let spec = spec(&json!({"url": "/api/search", "method": "post", "body": "{\"q\":1}", "headers": {"X-Client": "1"}, "like": "42"}), false).unwrap();
    assert_eq!(
        spec,
        json!({"url": "/api/search", "method": "POST", "body": "{\"q\":1}", "headers": {"x-client": "1"}, "like": "42"})
    );
    // A read sends no body, and only GET or HEAD.
    assert_eq!(spec_of_read("/api/page/1")["method"], "GET");
    assert!(
        super::spec(&json!({"url": "/api/x", "method": "DELETE"}), true)
            .unwrap_err()
            .contains("GET, HEAD")
    );
    assert!(
        super::spec(&json!({"method": "GET"}), true)
            .unwrap_err()
            .contains("\"url\"")
    );
    assert!(super::spec(&json!({"url": "/x", "headers": {"bad name": "v"}}), false).is_err());
    assert!(
        super::spec(
            &json!({"url": "/x", "headers": {"x-a": "line\r\nbreak"}}),
            false
        )
        .is_err()
    );
}

fn spec_of_read(url: &str) -> serde_json::Value {
    super::spec(&json!({"url": url, "body": "ignored"}), true).unwrap()
}

#[test]
fn an_answer_says_its_status_and_what_came_back_and_another_site_is_told_as_that() {
    let answered = json!({"result": {"value": {"status": 200, "type": "application/json", "text": "{\"ok\":true}", "cut": false}}});
    assert_eq!(
        present_call(&answered).unwrap(),
        "HTTP 200 application/json\n\n{\"ok\":true}"
    );
    let other = json!({"result": {"value": {"otherSite": "https://app.example"}}});
    assert!(
        present_call(&other)
            .unwrap_err()
            .contains("https://app.example")
    );
    let failed = json!({"result": {"value": {"failed": "Failed to fetch"}}});
    assert!(
        present_call(&failed)
            .unwrap_err()
            .contains("Failed to fetch")
    );
}
