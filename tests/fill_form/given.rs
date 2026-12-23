//! Files, private details, frames, and controls that come only with another answer.

use super::*;

/// The entry that hands a control one of the run's files.
fn upload(at: usize, node: &PageNode, resource: &str) -> Action {
    let mut action = entry(at, node, &Text(""));
    action.kind = Kind::Upload { x: node.x + node.w / 2., y: node.y + node.h / 2., resource: resource.into(), file_name: String::new() };
    action
}

/// Files go first, since a page may write into its other fields what it reads out of one; what it wrote there is then put right.
/// The page says that it has the file, or the result says that it does not.
#[test]
fn a_file_goes_first_and_what_the_page_makes_of_it_is_put_right() {
    let folder = std::env::temp_dir().join(format!("sid-form-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let files: Vec<(String, PathBuf)> = ["letter", "photo"].map(|name| (name.to_string(), folder.join(format!("{name}-of-ada.txt")))).into();
    for (_, path) in &files {
        std::fs::write(path, "a made-up file").unwrap();
    }
    let vault = RunVault { files, resources: vec![Resource { id: "letter".into(), ..Resource::default() }, Resource { id: "photo".into(), ..Resource::default() }], ..RunVault::default() };
    let page = chromium(
        r#"<form><label>Name <input id="name"></label>
        <label for="letter">Attach a letter</label><input type="file" id="letter" style="display:none"><span id="shown"></span>
        <label>Photo <input type="file" id="photo"></label></form><pre id="heard"></pre><script>
        letter.addEventListener("change", () => {
            shown.textContent = letter.files[0].name;
            setTimeout(() => { document.getElementById("name").value = "MARSH, A."; }, 150);
        });
        photo.addEventListener("change", () => { photo.value = ""; });
        </script>"#,
    );
    let mut browser = tab(page).with_vault(vault, Secrets::default());
    let seen = look(&mut browser);
    let given = [entry(0, node(&seen, "Name"), &Text("Ada Marsh")), upload(1, node(&seen, "Attach a letter"), "letter"), upload(2, node(&seen, "Photo"), "photo")];
    let results = browser.act(&given).unwrap();
    assert!(results.iter().all(|result| result.ok), "{results:#?}");
    assert!(results[0].proved && results[1].proved, "{results:#?}");
    assert_eq!(results[1].detail, "attached letter-of-ada.txt");
    assert!(!results[2].proved && results[2].detail == "attached photo-of-ada.txt, and the page does not show it", "{results:#?}");
    assert_eq!(node(&look(&mut browser), "Name").value, "Ada Marsh");
    let _ = std::fs::remove_dir_all(folder);
}

/// A file handed to a control by itself, as after a fill, is read back as one of a fill is: the plan goes on, and the map names the file
/// the control holds. It was said once not to have been read back, on a page that had it, and was handed over a second time.
#[test]
fn a_file_handed_over_by_itself_is_read_back_and_stands_on_the_map() {
    let folder = std::env::temp_dir().join(format!("sid-form-alone-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join("report.txt");
    std::fs::write(&path, "a made-up file").unwrap();
    let vault = RunVault { files: vec![("report".to_string(), path.clone()), ("other".to_string(), path)], resources: ["report", "other"].map(|id| Resource { id: id.into(), ..Resource::default() }).into(), ..RunVault::default() };
    let page = chromium(r#"<form><label>Report <input type="file" id="report"></label><label>Other <input type="file" id="other"></label></form>
        <script>other.addEventListener("change", () => { other.value = ""; });</script>"#);
    let mut browser = tab(page).with_vault(vault, Secrets::default());
    let seen = look(&mut browser);
    assert_eq!(node(&seen, "Report").value, "");
    let alone = |id: &str, name: &str, resource: &str| Action { id: id.into(), entry: None, ..upload(0, node(&seen, name), resource) };
    let taken = browser.act(&[alone("s1a1", "Report", "report")]).unwrap();
    assert!(taken[0].ok && taken[0].proved && taken[0].detail == "attached report.txt", "{taken:#?}");
    let lost = browser.act(&[alone("s1a2", "Other", "other")]).unwrap();
    assert!(lost[0].ok && !lost[0].proved && lost[0].detail.contains("the page does not show it"), "{lost:#?}");
    let after = look(&mut browser);
    assert_eq!((node(&after, "Report").value.as_str(), node(&after, "Other").value.as_str()), ("report.txt", ""));
    let _ = std::fs::remove_dir_all(folder);
}

/// A private detail is typed by the browser's own input: no script is given its words, and what is told of it is that it stands there.
#[test]
fn no_script_is_given_the_words_of_a_private_detail() {
    let page = chromium(r#"<form><label>Name <input></label><label>Password <input type="password" id="word"></label><label>Card <input id="card" maxlength="6"></label></form>
        <pre id="heard"></pre><script>word.addEventListener("blur", () => { heard.textContent = JSON.stringify({length: word.value.length}); });</script>"#);
    let asked = page.calls();
    let secrets = Secrets::default();
    secrets.set(BTreeMap::from([("door".to_string(), "swordfish-77".to_string())]));
    let mut browser = tab(page).with_vault(RunVault::default(), secrets);
    let seen = look(&mut browser);
    let private = |at: usize, name: &str, text: &str, vault: Option<&str>| {
        let mut action = entry(at, node(&seen, name), &Text(""));
        action.kind = Kind::Type { text: text.into(), secret: true, vault: vault.map(str::to_owned) };
        action
    };
    let given = [private(0, "Password", "", Some("door")), entry(1, node(&seen, "Name"), &Text("Ada")), private(2, "Card", "99887766", None), private(3, "Name", "", Some("lost"))];
    let results = browser.act(&given).unwrap();
    assert!(results[0].ok && results[0].proved && results[1].proved, "{results:#?}");
    assert_eq!(results[2].detail, "it holds 6 characters where 8 were typed");
    assert!(results[3].error.contains("\"lost\" was not handed"), "{results:#?}");
    let told = format!("{results:?}");
    let asked = asked.lock().unwrap().clone();
    for words in ["swordfish-77", "99887766"] {
        assert!(!told.contains(words), "a result holds the private words: {told}");
        let with: Vec<&String> = asked.iter().filter(|line| line.contains(words)).collect();
        assert!(with.len() == 1 && with[0].contains("Input.insertText"), "{with:?}");
    }
    assert_eq!(heard(&mut browser)["length"], 12, "the page was told that the field was left");
}

/// The fields of a frame are filled with those of the page around it, whichever site the frame is of, and each result stands in the
/// place of its own entry.
#[test]
fn the_fields_of_frames_are_filled_with_the_page_s_own() {
    let own = r#"<form><label>Street <input></label><label>City <select><option></option><option>Bend</option></select></label></form>"#;
    let page = chromium(&format!(
        r#"<label>Name <input></label><iframe srcdoc="{}" width="400" height="120"></iframe>
        <iframe src="https://pay.example/form" width="400" height="160"></iframe><label>Note <input></label>"#,
        own.replace('"', "&quot;")
    ));
    page.fixture("GET", "https://pay.example/form", 200, r#"<label>Holder <input></label><label>Plan <select><option></option><option>Year</option></select></label><label><input type="checkbox"> Renew</label>"#, "text/html; charset=utf-8").unwrap();
    let mut browser = tab(page);
    let there = (0..40).any(|_| nodes(&look(&mut browser)).iter().any(|node| node.name == "Holder" && node.role == "textbox"));
    assert!(there, "the frame of the other site is not on the map");
    let given = [("Holder", Text("Ada Marsh")), ("Name", Text("Ada")), ("Plan", Pick("Year")), ("Street", Text("4 Mill Lane")), ("City", Pick("Bend")), ("Note", Text("Thanks")), ("Renew", Set(true))];
    all_hold(&fill(&mut browser, &given));
    let seen = look(&mut browser);
    for (name, value) in [("Holder", "Ada Marsh"), ("Name", "Ada"), ("Street", "4 Mill Lane"), ("Note", "Thanks"), ("Plan", "Year"), ("City", "Bend")] {
        assert_eq!(node(&seen, name).value, value, "{name}");
    }
}

/// Enter after a form was filled in goes to its last field, which had been left for the page to check it: a search is sent as a
/// person sends it.
#[test]
fn a_key_after_a_fill_is_for_the_last_field() {
    let mut browser = browser(
        r#"<form id="seek" role="search"><label>Search <input type="search" name="q"></label></form><pre id="heard"></pre><script>
        seek.addEventListener("submit", event => { event.preventDefault(); heard.textContent = JSON.stringify({sent: seek.q.value}); });</script>"#,
    );
    all_hold(&fill(&mut browser, &[("Search", Text("otters"))]));
    let enter = Action::new("a2", Kind::Key { keys: "Enter".into() });
    let results = browser.act(std::slice::from_ref(&enter)).unwrap();
    assert!(results[0].ok, "{results:?}");
    assert_eq!(heard(&mut browser)["sent"], "otters");
}

/// A field that no look showed, since an earlier answer of the same form brings it, is named by its words and filled when it comes.
/// One that never comes is told as not there.
#[test]
fn a_field_an_answer_brings_is_filled_by_its_name() {
    let mut browser = browser(
        r#"<form id="f"><label>Do you have a boat? <select id="boat"><option></option><option>Yes</option><option>No</option></select></label></form><script>
        boat.addEventListener("change", () => setTimeout(() => {
            f.insertAdjacentHTML("beforeend", '<label>Name of the boat <input></label><label><input type="checkbox"> It has a motor</label>');
        }, 700));</script>"#,
    );
    let seen = look(&mut browser);
    let named = |at: usize, label: &str, text: &str| -> Action {
        serde_json::from_value(json!({"id": format!("s1a1e{at}"), "kind": "type", "text": text, "label": label, "entry": {"of": "s1a1"}})).unwrap()
    };
    let given = [entry(0, node(&seen, "Do you have a boat?"), &Pick("Yes")), named(2, "Name of the boat", "Otter"), named(3, "It has a motor", "yes"), named(4, "Number of oars", "2")];
    let results = browser.act(&given).unwrap();
    assert!(results[..3].iter().all(|result| result.ok && result.proved), "{results:#?}");
    assert!(!results[3].ok && results[3].error.contains("Number of oars"), "{results:#?}");
    let seen = look(&mut browser);
    assert_eq!(node(&seen, "Name of the boat").value, "Otter");
    assert!(node(&seen, "It has a motor").states.iter().any(|state| state == "checked"), "{:?}", node(&seen, "It has a motor"));
}

/// A control says which files it takes, as the page wrote it, and a file of another kind is told as one, whatever the page makes of it.
#[test]
fn a_control_says_which_files_it_takes() {
    let folder = std::env::temp_dir().join(format!("sid-kinds-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let files: Vec<(String, PathBuf)> = [("page", "letter.pdf"), ("note", "letter.txt")].map(|(id, name)| (id.to_string(), folder.join(name))).into();
    for (_, path) in &files {
        std::fs::write(path, "a made-up file").unwrap();
    }
    let vault = RunVault { files, resources: ["page", "note"].map(|id| Resource { id: id.into(), ..Resource::default() }).into(), ..RunVault::default() };
    let page = chromium(r#"<form><label>Letter <input type="file" accept=".pdf,.docx"></label><label>Papers <input type="file" accept="application/pdf" multiple></label><label>Anything <input type="file"></label></form>"#);
    let mut browser = tab(page).with_vault(vault, Secrets::default());
    let seen = look(&mut browser);
    let takes = |name: &str| node(&seen, name).takes.clone();
    assert_eq!([takes("Letter"), takes("Papers"), takes("Anything")], [".pdf,.docx".to_string(), "application/pdf, several files".into(), String::new()]);
    let lines = seen.page.as_ref().unwrap().text(&seen.viewport);
    assert!(lines.contains("type=file takes .pdf,.docx"), "{lines}");
    let given = [upload(0, node(&seen, "Letter"), "note"), upload(1, node(&seen, "Papers"), "page"), upload(2, node(&seen, "Anything"), "note")];
    let results = browser.act(&given).unwrap();
    let told: Vec<&str> = results.iter().map(|result| result.detail.as_str()).collect();
    assert_eq!(told, ["attached letter.txt, and the page asks for another kind of file there: .pdf,.docx", "attached letter.pdf", "attached letter.txt"]);
    assert_eq!(results.iter().map(|result| result.proved).collect::<Vec<_>>(), [false, true, true]);
    let _ = std::fs::remove_dir_all(folder);
}

/// A word of the file's name that the page said already is no sign of the file. Its whole name is one, and so is one more place that
/// says the word.
#[test]
fn what_the_page_said_before_is_no_sign_of_a_file() {
    let folder = std::env::temp_dir().join(format!("sid-signs-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let files: Vec<(String, PathBuf)> = ["letter", "photo", "plan", "note"].map(|name| (name.to_string(), folder.join(format!("{name}.txt")))).into();
    for (_, path) in &files {
        std::fs::write(path, "a made-up file").unwrap();
    }
    let resources = files.iter().map(|(id, _)| Resource { id: id.clone(), ..Resource::default() }).collect();
    let page = chromium(
        r#"<form><label>Attach your letter <input type="file" id="a"></label><label>Attach a photo <input type="file" id="b"></label><p id="b-shown"></p>
        <label>Attach the plan <input type="file" id="c"></label><p id="c-shown"></p><label>Attach a note <input type="file" id="d"></label></form><script>
        // Each lets go of the file it was given, as a page does that sends it on at once; the last keeps it.
        a.addEventListener("change", () => { a.value = ""; });
        b.addEventListener("change", () => { b.value = ""; document.getElementById("b-shown").textContent = "photo: received"; });
        c.addEventListener("change", () => { c.value = ""; document.getElementById("c-shown").textContent = "plan.txt"; });
        </script>"#,
    );
    let mut browser = tab(page).with_vault(RunVault { files, resources, ..RunVault::default() }, Secrets::default());
    let seen = look(&mut browser);
    let given = [("Attach your letter", "letter"), ("Attach a photo", "photo"), ("Attach the plan", "plan"), ("Attach a note", "note")];
    let given: Vec<Action> = given.iter().enumerate().map(|(at, (name, resource))| upload(at, node(&seen, name), resource)).collect();
    let results = browser.act(&given).unwrap();
    let told: Vec<(bool, &str)> = results.iter().map(|result| (result.proved, result.detail.as_str())).collect();
    assert_eq!(told, [(false, "attached letter.txt, and the page does not show it"), (true, "attached photo.txt"), (true, "attached plan.txt"), (true, "attached note.txt")]);
    let _ = std::fs::remove_dir_all(folder);
}
