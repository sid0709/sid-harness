use super::*;

struct Chat {
    _folder: tempfile::TempDir,
    files: Workspace,
}

impl Chat {
    /// A chat with a file of each origin.
    fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let files = Workspace::open(folder.path().join("files"));
        for (name, bytes, origin) in [("given.csv", "a,1\n", Origin::Given), ("made.csv", "b,2\n", Origin::Made), ("saved/page.html", "<p>c", Origin::Saved), ("shot.png", "\u{89}PNG", Origin::Picture)] {
            files.write(name, bytes.as_bytes(), origin, "as it came").unwrap();
        }
        Self { _folder: folder, files }
    }

    fn lent(&self) -> Lent {
        let lent = Lent::of(&self.files).unwrap();
        assert!(lent.missing.is_empty(), "{:?}", lent.missing);
        lent
    }

    fn holds(&self, name: &str) -> Option<String> {
        self.files.path(name).filter(|_| self.files.files().iter().any(|file| file.name == name)).map(|path| fs::read_to_string(path).unwrap())
    }

    fn names(&self) -> Vec<String> {
        self.files.files().into_iter().map(|file| file.name).collect()
    }
}

/// The names of the files that came back, each with what is said of it.
fn told(left: &Left) -> Vec<(&str, &str)> {
    left.files.iter().map(|(file, said)| (file.name.as_str(), said.as_str())).collect()
}

#[test]
fn a_program_that_only_reads_changes_nothing_and_leaves_no_folder() {
    let chat = Chat::new();
    let before = (chat.files.files(), fs::read(chat.files.folder().join(super::super::LIST)).unwrap());
    let lent = chat.lent();
    let folder = lent.folder().to_owned();
    assert_ne!(folder, chat.files.folder());
    assert_eq!(fs::read_to_string(folder.join("saved/page.html")).unwrap(), "<p>c");
    assert!(!folder.join(super::super::LIST).exists(), "the list of the files is none of them");
    let left = lent.back(&chat.files);
    assert!(left.files.is_empty() && left.gone.is_empty() && left.notes.is_empty(), "{left:?}");
    assert_eq!((chat.files.files(), fs::read(chat.files.folder().join(super::super::LIST)).unwrap()), before);
    assert!(!folder.exists());
}

#[test]
fn what_a_program_makes_changes_and_takes_away_is_so_in_the_chat() {
    let chat = Chat::new();
    chat.files.write("old/one.txt", b"1", Origin::Made, "").unwrap();
    let lent = chat.lent();
    fs::write(lent.folder().join("made.csv"), "b,3\n").unwrap();
    fs::create_dir_all(lent.folder().join("out/deep")).unwrap();
    fs::write(lent.folder().join("out/deep/new.txt"), "new").unwrap();
    fs::remove_dir_all(lent.folder().join("old")).unwrap();
    // The same bytes written again are no change.
    fs::write(lent.folder().join("given.csv"), "a,1\n").unwrap();
    let left = lent.back(&chat.files);
    assert_eq!(told(&left), [("made.csv", ""), ("out/deep/new.txt", "")]);
    assert_eq!((left.gone.as_slice(), left.notes.len()), (["old/one.txt".to_owned()].as_slice(), 0));
    assert_eq!((left.files[0].0.note.as_str(), left.files[0].0.origin), ("as it came", Origin::Made), "a file made anew keeps what was said of it");
    assert_eq!((chat.holds("made.csv").as_deref(), chat.holds("out/deep/new.txt").as_deref()), (Some("b,3\n"), Some("new")));
    assert_eq!(chat.names(), ["given.csv", "saved/page.html", "shot.png", "made.csv", "out/deep/new.txt"]);
    assert!(!chat.files.folder().join("old").exists(), "a folder left empty goes too");
    assert_eq!(Workspace::open(chat.files.folder()).files(), chat.files.files(), "the list is kept");
}

#[test]
fn what_was_not_made_here_stays_as_it_came_whatever_a_program_does_to_it() {
    let chat = Chat::new();
    let lent = chat.lent();
    fs::write(lent.folder().join("given.csv"), "a,9\n").unwrap();
    fs::remove_file(lent.folder().join("saved/page.html")).unwrap();
    fs::rename(lent.folder().join("shot.png"), lent.folder().join("proof.png")).unwrap();
    let left = lent.back(&chat.files);
    assert_eq!(told(&left), [("given (2).csv", "in place of given.csv, which stays as it came"), ("proof.png", "")]);
    assert_eq!(left.files[0].0.line(), "given (2).csv — CSV table, 4 bytes, made in this chat: from given.csv");
    assert_eq!(left.notes, ["Still there, for what was not made in this chat stays as it came: saved/page.html, shot.png."]);
    assert!(left.gone.is_empty());
    let kept = |name: &str| chat.holds(name).unwrap();
    assert_eq!([kept("given.csv"), kept("given (2).csv"), kept("saved/page.html"), kept("shot.png")], ["a,1\n", "a,9\n", "<p>c", "\u{89}PNG"]);
    assert_eq!(Workspace::open(chat.files.folder()).files(), chat.files.files(), "what is said of them is kept too");
}

#[test]
fn a_change_is_seen_though_the_file_is_as_long_and_as_old_as_before() {
    let chat = Chat::new();
    let lent = chat.lent();
    let path = lent.folder().join("made.csv");
    let before = fs::metadata(&path).unwrap().modified().unwrap();
    fs::write(&path, "b,7\n").unwrap();
    fs::File::options().write(true).open(&path).unwrap().set_modified(before).unwrap();
    assert_eq!(fs::metadata(&path).unwrap().modified().unwrap(), before);
    assert_eq!(told(&lent.back(&chat.files)), [("made.csv", "")]);
    assert_eq!(chat.holds("made.csv").as_deref(), Some("b,7\n"));
}

#[test]
fn of_two_programs_at_the_same_time_neither_writes_over_the_other() {
    let chat = Chat::new();
    let (one, other) = (chat.lent(), chat.lent());
    fs::write(one.folder().join("made.csv"), "one").unwrap();
    fs::write(one.folder().join("both.txt"), "one").unwrap();
    fs::write(other.folder().join("made.csv"), "other").unwrap();
    fs::write(other.folder().join("Both.txt"), "other").unwrap();
    assert_eq!(told(&one.back(&chat.files)), [("both.txt", ""), ("made.csv", "")]);
    let left = other.back(&chat.files);
    assert_eq!(told(&left), [("Both (2).txt", "written as \"Both.txt\""), ("made (2).csv", "in place of made.csv, which something else changed meanwhile")]);
    let kept = |name: &str| chat.holds(name).unwrap();
    assert_eq!([kept("made.csv"), kept("both.txt"), kept("made (2).csv"), kept("Both (2).txt")], ["one", "one", "other", "other"]);
    // One takes away what the other has changed meanwhile.
    let (one, other) = (chat.lent(), chat.lent());
    fs::remove_file(one.folder().join("made.csv")).unwrap();
    fs::write(other.folder().join("made.csv"), "newer").unwrap();
    other.back(&chat.files);
    let left = one.back(&chat.files);
    assert!(left.gone.is_empty() && left.notes == ["Still there, for something else changed them meanwhile: made.csv."], "{left:?}");
    assert_eq!(chat.holds("made.csv").as_deref(), Some("newer"));
}

/// The names a program finds, folders within the folder too.
fn found(lent: &Lent) -> Vec<String> {
    names::Found::under(lent.folder()).unwrap().files
}

#[test]
fn a_parts_program_finds_its_own_files_and_those_for_all_and_leaves_its_own() {
    let chat = Chat::new();
    chat.files.write("letter.md", b"Dear", Origin::Made, "for all").unwrap();
    chat.files.write("data/rows.csv", b"1", Origin::Made, "").unwrap();
    let [north, south]: [Workspace; 2] = chat.files.parts(&["North branch", "South branch"]).try_into().unwrap();
    north.write("notes.txt", b"north", Origin::Made, "").unwrap();
    south.write("notes.txt", b"south", Origin::Made, "").unwrap();
    let for_all = ["data/rows.csv", "given.csv", "letter.md", "made.csv", "notes.txt", "saved/page.html", "shot.png"];

    // Both at the same time, on the same names: each changes what is for all, writes a file and changes one of its own.
    let programs = [&north, &south].map(|part| Lent::of(part).unwrap());
    for (lent, says) in programs.iter().zip(["north", "south"]) {
        assert_eq!(found(lent), for_all, "each once, and none of the other part's");
        assert_eq!(fs::read_to_string(lent.folder().join("notes.txt")).unwrap(), says);
        fs::write(lent.folder().join("letter.md"), format!("Dear {says}")).unwrap();
        fs::write(lent.folder().join("notes.txt"), format!("{says}, read")).unwrap();
        fs::write(lent.folder().join("out.pdf"), says).unwrap();
        fs::remove_file(lent.folder().join("data/rows.csv")).unwrap();
    }
    let [one, other] = programs;
    let left = one.back(&north);
    assert_eq!(
        told(&left),
        [("North branch/letter.md", "in place of letter.md, which stays as it is for the others"), ("North branch/notes.txt", ""), ("North branch/out.pdf", "")],
        "by the names the files tool knows"
    );
    assert_eq!(left.notes, ["Still there, for the others need them too: data/rows.csv."]);
    assert!(left.gone.is_empty());
    let left = other.back(&south);
    assert_eq!(left.files.iter().map(|(file, _)| file.name.as_str()).collect::<Vec<_>>(), ["South branch/letter.md", "South branch/notes.txt", "South branch/out.pdf"]);
    let kept = |name: &str| chat.holds(name).unwrap();
    assert_eq!([kept("letter.md"), kept("North branch/letter.md"), kept("South branch/letter.md")], ["Dear", "Dear north", "Dear south"]);
    assert_eq!([kept("North branch/out.pdf"), kept("South branch/out.pdf"), kept("North branch/notes.txt"), kept("data/rows.csv")], ["north", "south", "north, read", "1"]);

    // The next one finds what the last one left, under the name it gave it, and its own letter in the place of the one for all.
    let lent = Lent::of(&north).unwrap();
    assert_eq!(found(&lent), ["data/rows.csv", "given.csv", "letter.md", "made.csv", "notes.txt", "out.pdf", "saved/page.html", "shot.png"]);
    assert_eq!(fs::read_to_string(lent.folder().join("letter.md")).unwrap(), "Dear north");
    fs::write(lent.folder().join("letter.md"), "Dear all").unwrap();
    fs::remove_file(lent.folder().join("out.pdf")).unwrap();
    let left = lent.back(&north);
    assert_eq!((told(&left), left.gone.as_slice()), (vec![("North branch/letter.md", "")], ["North branch/out.pdf".to_owned()].as_slice()));
    assert_eq!([kept("letter.md"), kept("North branch/letter.md"), kept("South branch/out.pdf")], ["Dear", "Dear all", "south"]);

    // Whoever gave the parts out finds them all, by their full names.
    assert!(found(&chat.lent()).contains(&"South branch/out.pdf".to_owned()));
}

#[test]
fn a_part_keeps_what_it_did_not_make_in_its_own_folder_as_well() {
    let chat = Chat::new();
    let [part]: [Workspace; 1] = chat.files.parts(&["North"]).try_into().unwrap();
    part.add("sent.png", b"as sent", Origin::Picture, "").unwrap();
    let lent = Lent::of(&part).unwrap();
    fs::write(lent.folder().join("sent.png"), "smaller").unwrap();
    fs::write(lent.folder().join("9:30.txt"), "t").unwrap();
    assert_eq!(told(&lent.back(&part)), [("North/9-30.txt", "written as \"9:30.txt\""), ("North/sent (2).png", "in place of North/sent.png, which stays as it came")]);
    assert_eq!(chat.holds("North/sent.png").as_deref(), Some("as sent"));
}

#[test]
fn a_file_takes_the_place_of_a_folder_and_a_folder_that_of_a_file() {
    let chat = Chat::new();
    chat.files.write("a/x.txt", b"x", Origin::Made, "").unwrap();
    chat.files.write("b", b"b", Origin::Made, "").unwrap();
    let lent = chat.lent();
    fs::remove_dir_all(lent.folder().join("a")).unwrap();
    fs::write(lent.folder().join("a"), "now a file").unwrap();
    fs::remove_file(lent.folder().join("b")).unwrap();
    fs::create_dir(lent.folder().join("b")).unwrap();
    fs::write(lent.folder().join("b/y.txt"), "y").unwrap();
    // The person's own file keeps its place: what would need it is told, not lost in silence.
    fs::remove_file(lent.folder().join("given.csv")).unwrap();
    fs::create_dir(lent.folder().join("given.csv")).unwrap();
    fs::write(lent.folder().join("given.csv/z.txt"), "z").unwrap();
    let left = lent.back(&chat.files);
    assert_eq!(told(&left), [("a", ""), ("b/y.txt", "")]);
    assert_eq!(left.gone, ["a/x.txt", "b"]);
    assert!(left.notes[0].starts_with("Still there, ") && left.notes[0].ends_with(": given.csv.") && left.notes[1].starts_with("These could not be kept: given.csv/z.txt ("), "{:?}", left.notes);
    assert_eq!((chat.holds("a").as_deref(), chat.holds("b/y.txt").as_deref(), chat.holds("given.csv").as_deref()), (Some("now a file"), Some("y"), Some("a,1\n")));
}

#[test]
fn names_the_chat_does_not_take_are_changed_or_told() {
    let chat = Chat::new();
    let lent = chat.lent();
    fs::write(lent.folder().join("9:30?.txt"), "t").unwrap();
    // As a disk may give it: the letters in the parts they are made of. That is the same name.
    fs::write(lent.folder().join("\u{1112}\u{1161}\u{11AB}.txt"), "h").unwrap();
    // Two names that come out as one are two files.
    fs::write(lent.folder().join("9|30|.txt"), "u").unwrap();
    fs::write(lent.folder().join(".state.json"), "{}").unwrap();
    fs::create_dir(lent.folder().join(".cache")).unwrap();
    fs::write(lent.folder().join(".cache/x.txt"), "x").unwrap();
    fs::create_dir(lent.folder().join("__pycache__")).unwrap();
    fs::write(lent.folder().join("__pycache__/x.pyc"), "x").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink("/etc/hosts", lent.folder().join("hosts")).unwrap();
    let left = lent.back(&chat.files);
    assert_eq!(told(&left), [("9-30-.txt", "written as \"9:30?.txt\""), ("9-30- (2).txt", "written as \"9|30|.txt\""), ("한.txt", "")]);
    assert_eq!((chat.holds("9-30-.txt").as_deref(), chat.holds("9-30- (2).txt").as_deref()), (Some("t"), Some("u")));
    #[cfg(unix)]
    assert_eq!(left.notes, ["Not kept, being links or having names the chat does not take: .cache, .state.json, hosts."]);
    assert!(chat.files.find("9-30-.txt").is_some() && chat.files.find("hosts").is_none());
}

#[test]
fn a_file_that_cannot_be_copied_is_told_and_the_others_are_lent() {
    let chat = Chat::new();
    fs::remove_file(chat.files.path("made.csv").unwrap()).unwrap();
    let lent = Lent::of(&chat.files).unwrap();
    assert!(lent.missing.len() == 1 && lent.missing[0].starts_with("made.csv ("), "{:?}", lent.missing);
    assert!(lent.folder().join("given.csv").exists());
    fs::write(lent.folder().join("made.csv"), "anew").unwrap();
    assert_eq!(told(&lent.back(&chat.files)), [("made (2).csv", "written as \"made.csv\"")]);
}

#[cfg(unix)]
#[test]
fn what_cannot_be_read_any_more_is_told_and_not_taken_for_gone() {
    use std::os::unix::fs::PermissionsExt;
    let mode = |path: &Path, mode: u32| fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
    let chat = Chat::new();
    chat.files.write("out/kept.txt", b"kept", Origin::Made, "").unwrap();
    chat.files.write("outer.txt", b"outer", Origin::Made, "").unwrap();
    let lent = chat.lent();
    fs::write(lent.folder().join("out/new.txt"), "new").unwrap();
    fs::remove_file(lent.folder().join("outer.txt")).unwrap();
    mode(&lent.folder().join("out"), 0);
    let folder = lent.folder().to_owned();
    let left = lent.back(&chat.files);
    assert!(left.notes.len() == 1 && left.notes[0].starts_with("These could not be kept: what is in out ("), "{left:?}");
    assert_eq!((left.gone.as_slice(), chat.holds("out/kept.txt").as_deref()), (["outer.txt".to_owned()].as_slice(), Some("kept")), "only what is known to be gone goes");
    // A folder nobody may read is left behind when nothing opens it again: what runs the programs does (`Workshop::run`).
    mode(&folder.join("out"), 0o700);
    fs::remove_dir_all(&folder).unwrap();

    // The folder itself is gone, or cannot be read.
    let before = chat.names();
    for harm in [&|folder: &Path| fs::remove_dir_all(folder).unwrap(), &|folder: &Path| mode(folder, 0)] as [&dyn Fn(&Path); 2] {
        let lent = chat.lent();
        let folder = lent.folder().to_owned();
        harm(&folder);
        let left = lent.back(&chat.files);
        assert!(left.files.is_empty() && left.gone.is_empty() && left.notes[0].starts_with("Nothing it did to the files is kept"), "{left:?}");
        if folder.exists() {
            mode(&folder, 0o700);
            fs::remove_dir_all(&folder).unwrap();
        }
    }
    assert_eq!(chat.names(), before);
}

#[cfg(unix)]
#[test]
fn what_the_disk_does_not_let_go_of_is_told_and_stays() {
    use std::os::unix::fs::PermissionsExt;
    let chat = Chat::new();
    chat.files.write("out/kept.txt", b"kept", Origin::Made, "").unwrap();
    let held = |mode: u32| fs::set_permissions(chat.files.folder().join("out"), fs::Permissions::from_mode(mode)).unwrap();
    let lent = chat.lent();
    fs::remove_file(lent.folder().join("out/kept.txt")).unwrap();
    held(0o500);
    let left = lent.back(&chat.files);
    held(0o700);
    assert!(left.gone.is_empty() && left.notes.len() == 1 && left.notes[0].starts_with("These could not be taken away: out/kept.txt ("), "{left:?}");
    assert_eq!(chat.holds("out/kept.txt").as_deref(), Some("kept"));
}

#[cfg(unix)]
#[test]
fn the_folder_of_a_program_is_its_own_and_new() {
    use std::os::unix::fs::PermissionsExt;
    let one = Own::new().unwrap();
    assert_eq!(fs::metadata(&one.0).unwrap().permissions().mode() & 0o777, 0o700, "nobody else reads it");
    let (start, number) = one.0.to_str().unwrap().rsplit_once('-').unwrap();
    let number: u32 = number.parse().unwrap();
    // As an app that ended in the middle and had the same number left them.
    let left: Vec<PathBuf> = (1..=60).map(|more| PathBuf::from(format!("{start}-{}", number + more))).filter(|path| fs::create_dir(path).is_ok()).collect();
    let next = Own::new().unwrap();
    assert!(!left.is_empty() && !left.contains(&next.0) && next.0.exists());
    left.iter().for_each(|path| fs::remove_dir(path).unwrap());
}

#[test]
fn of_many_files_that_stay_the_first_are_named_and_the_others_counted() {
    let chat = Chat::new();
    for number in 0..30 {
        chat.files.write(&format!("page {number:02}.html"), b"p", Origin::Saved, "").unwrap();
    }
    let lent = chat.lent();
    for entry in fs::read_dir(lent.folder()).unwrap().flatten().filter(|entry| entry.file_name() != "saved") {
        fs::remove_file(entry.path()).unwrap();
    }
    let left = lent.back(&chat.files);
    assert_eq!(left.gone, ["made.csv"]);
    assert!(left.notes.len() == 1 && left.notes[0].contains(": given.csv, page 00.html, ") && left.notes[0].ends_with(", page 18.html and 12 more."), "{:?}", left.notes);
    assert_eq!(chat.files.files().len(), 33);
}

/// The list is written when a file only went, and not at all when nothing came of the program.
#[test]
fn the_list_of_the_files_is_written_when_something_came_of_a_program() {
    let chat = Chat::new();
    let lent = chat.lent();
    fs::remove_file(lent.folder().join("made.csv")).unwrap();
    let left = lent.back(&chat.files);
    assert_eq!((left.gone.as_slice(), left.files.len()), (["made.csv".to_owned()].as_slice(), 0));
    assert!(!Workspace::open(chat.files.folder()).files().iter().any(|file| file.name == "made.csv"));
    let folder = tempfile::tempdir().unwrap();
    let empty = Workspace::open(folder.path().join("files"));
    Lent::of(&empty).unwrap().back(&empty);
    assert!(!empty.folder().exists(), "a chat without files has no folder for them");
}

#[test]
fn a_chat_with_no_files_gets_those_a_program_makes() {
    let folder = tempfile::tempdir().unwrap();
    let files = Workspace::open(folder.path().join("never made"));
    let lent = Lent::of(&files).unwrap();
    fs::write(lent.folder().join("first.txt"), "1").unwrap();
    assert_eq!(told(&lent.back(&files)), [("first.txt", "")]);
    assert_eq!(fs::read_to_string(files.path("first.txt").unwrap()).unwrap(), "1");
}

#[test]
fn many_files_are_taken_over_in_little_time() {
    let chat = Chat::new();
    let lent = chat.lent();
    for number in 0..3_000 {
        fs::write(lent.folder().join(format!("part-{number:05}.txt")), "x").unwrap();
    }
    let started = std::time::Instant::now();
    let left = lent.back(&chat.files);
    let took = started.elapsed();
    assert_eq!((left.files.len(), chat.files.files().len()), (3_000, 3_004));
    // Keeping the list once for every file, or comparing each name with all the others, takes many times as long.
    assert!(took < std::time::Duration::from_secs(8), "{took:?}");
}

#[test]
fn the_names_told_are_few() {
    let names = |many: usize| (0..many).map(|number| number.to_string()).collect::<Vec<_>>();
    assert_eq!(few(&names(3)), "0, 1, 2");
    assert!(few(&names(25)).ends_with("18, 19 and 5 more"));
}
