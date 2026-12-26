//! A check is known whatever language the page and the check are in.

use super::*;

#[test]
fn a_check_is_known_in_every_language_by_its_frame_and_its_page() {
    let framed = |frame: &str, label: &str| {
        let mut obs = page(&[
            ("frame", frame),
            ("checkbox", label),
            ("checkbox", "利用規約に同意する"),
        ]);
        obs.page.as_mut().unwrap().nodes[1].frame = 1;
        obs
    };
    for (frame, label, skill) in [
        (
            "Widget mit Kontrollkästchen für hCaptcha-Sicherheitsabfrage",
            "Ich bin ein Mensch",
            HCAPTCHA,
        ),
        ("reCAPTCHA", "私はロボットではありません", skill::CAPTCHA),
        (
            "Widget contenant un défi de sécurité Cloudflare",
            "Vérifiez que vous êtes humain",
            TURNSTILE,
        ),
    ] {
        let found = detect(&framed(frame, label)).unwrap();
        assert_eq!(
            (found.skill, found.check),
            (skill, Check::Interactive),
            "{label}"
        );
    }
    let mut ticked = framed("reCAPTCHA", "私はロボットではありません");
    ticked.page.as_mut().unwrap().nodes[1].states = vec!["checked".into()];
    assert_eq!(detect(&ticked).unwrap().check, Check::Passed);
    // The page's own box beside the frame, and one in the frame of something else.
    assert!(
        detect(&page(&[
            ("frame", "reCAPTCHA"),
            ("checkbox", "利用規約に同意する")
        ]))
        .is_none()
    );
    assert!(detect(&framed("Kontaktformular", "Ich stimme zu")).is_none());

    // The page that Cloudflare shows before a site.
    let words = [
        ("heading", "local.example"),
        ("text", "Verbindung wird überprüft"),
        ("text", "Ray ID: 9b1f"),
        ("link", "Cloudflare"),
    ];
    let found = detect(&page(&words)).unwrap();
    assert_eq!((found.skill, found.check), (TURNSTILE, Check::Checking));
    // One that says the site cannot be reached has a heading of its own.
    assert!(detect(&page(&[("heading", "Error 522"), words[2], words[3]])).is_none());
}
