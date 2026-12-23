use super::*;

fn workspace() -> (tempfile::TempDir, Workspace) {
    let folder = tempfile::tempdir().unwrap();
    let workspace = Workspace::open(folder.path().join("files"));
    (folder, workspace)
}

/// The list of the files as the disk has it.
fn kept_list(workspace: &Workspace) -> Vec<WorkFile> {
    serde_json::from_slice(&std::fs::read(workspace.folder().join(LIST)).unwrap()).unwrap()
}

#[test]
fn a_file_the_person_gave_is_kept_as_it_was_and_the_same_one_given_again_is_the_one_it_has() {
    let (folder, workspace) = workspace();
    let outside = folder.path().join("Report.pdf");
    std::fs::write(&outside, b"%PDF-1.4 one").unwrap();
    let given = workspace.give(&outside).unwrap();
    assert_eq!((given.name.as_str(), given.media.as_str(), given.origin), ("Report.pdf", "application/pdf", Origin::Given));
    assert_eq!(workspace.give(&outside).unwrap(), given);
    std::fs::write(&outside, b"%PDF-1.4 two").unwrap();
    assert_eq!(workspace.give(&outside).unwrap().name, "Report (2).pdf");
    let made = workspace.write("report.PDF", b"%PDF-1.4 made", Origin::Made, "").unwrap();
    assert_eq!(made.name, "report (3).PDF", "what the person gave is not written over");
    assert_eq!(std::fs::read(workspace.path("Report.pdf").unwrap()).unwrap(), b"%PDF-1.4 one");
    assert_eq!(workspace.files().len(), 3);
    let mut only_read = std::fs::metadata(&outside).unwrap().permissions();
    only_read.set_readonly(true);
    let sealed = folder.path().join("sealed.txt");
    std::fs::write(&sealed, b"sealed").unwrap();
    std::fs::set_permissions(&sealed, only_read).unwrap();
    let copy = workspace.folder().join(workspace.give(&sealed).unwrap().name);
    assert!(!std::fs::metadata(copy).unwrap().permissions().readonly(), "the chat's copy can be taken away again");
    assert!(workspace.give(folder.path()).unwrap_err().ends_with(" is not a file."));
    assert!(workspace.give(&folder.path().join("none")).is_err());
}

#[test]
fn a_file_the_run_made_is_written_over_and_keeps_its_note_until_it_gets_another() {
    let (_folder, workspace) = workspace();
    workspace.write("out/notes.md", b"one", Origin::Made, "What was\n found").unwrap();
    let again = workspace.write("OUT/Notes.md", b"longer than one", Origin::Made, "").unwrap();
    assert_eq!((again.name.as_str(), again.note.as_str(), again.bytes), ("out/notes.md", "What was found", 15));
    assert_eq!(workspace.files().len(), 1);
    assert_eq!(workspace.table(), "- out/notes.md — Markdown text, 15 bytes, made in this chat: What was found");
    assert!(std::fs::read_dir(workspace.folder().join("out")).unwrap().count() == 1, "nothing is left beside it");
    // Nor when it cannot take its place.
    std::fs::create_dir(workspace.folder().join("out/taken.txt")).unwrap();
    assert!(workspace.write("out/taken.txt", b"x", Origin::Made, "").unwrap_err().starts_with("out/taken.txt could not be written: "));
    assert_eq!(std::fs::read_dir(workspace.folder().join("out")).unwrap().count(), 2);
}

#[test]
fn a_name_never_leads_out_of_the_folder_and_is_one_a_disk_takes() {
    for name in ["../up.txt", "a/../../b", "..", "a\\..\\b"] {
        assert!(names::safe(name).is_err(), "{name}");
    }
    assert!(names::safe("  ").is_err() && names::safe("///").is_err());
    assert_eq!(names::safe("/etc/hosts").unwrap(), "etc/hosts");
    assert_eq!(names::safe(".hidden/.x.txt").unwrap(), "hidden/x.txt");
    assert_eq!(names::safe("a:b?.txt\n").unwrap(), "a-b-.txt");
    assert_eq!(names::safe("one\ttwo\u{7}.txt").unwrap(), "one-two-.txt");
    let long = names::safe(&format!("{}.pdf", "이".repeat(200))).unwrap();
    assert!(long.len() <= 200 && long.ends_with("이.pdf"), "{long}");
    // "한글" as a disk may keep it, in the parts its letters are made of.
    assert_eq!(names::safe("\u{1112}\u{1161}\u{11AB}\u{1100}\u{1173}\u{11AF}.txt").unwrap(), "한글.txt");
}

#[test]
fn a_name_means_the_file_it_can_only_be() {
    let (_folder, workspace) = workspace();
    for name in ["shots/one.png", "resume.html", "resume.pdf", "data.csv", "old/data.csv"] {
        workspace.write(name, b"x", Origin::Made, "").unwrap();
    }
    let found = |name: &str| workspace.find(name).map(|file| file.name);
    assert_eq!(found("one.png").as_deref(), Some("shots/one.png"));
    assert_eq!(found("\"One\"").as_deref(), Some("shots/one.png"));
    assert_eq!(found("data.csv").as_deref(), Some("data.csv"), "the one named so, though another ends alike");
    assert_eq!(found("RESUME.PDF").as_deref(), Some("resume.pdf"));
    assert_eq!(found("DATA.CSV").as_deref(), Some("data.csv"), "in whatever letters");
    assert_eq!(found("resume"), None, "it can be two");
    assert_eq!(found("old/data").as_deref(), Some("old/data.csv"));
    assert_eq!(found("data").as_deref(), Some("data.csv"), "the one whose whole name it is, but for its end");
    assert_eq!(found("other.txt"), None);
}

#[test]
fn what_a_program_wrote_changed_and_took_away_is_seen() {
    let (_folder, workspace) = workspace();
    workspace.write("a.txt", b"one", Origin::Given, "from the person").unwrap();
    workspace.write("b.txt", b"two", Origin::Made, "").unwrap();
    assert!(workspace.changes().is_empty());
    std::fs::write(workspace.folder().join("a.txt"), b"one and more").unwrap();
    std::fs::remove_file(workspace.folder().join("b.txt")).unwrap();
    std::fs::create_dir_all(workspace.folder().join("plots/__pycache__")).unwrap();
    std::fs::write(workspace.folder().join("plots/c.png"), b"\x89PNG\r\n\x1a\n").unwrap();
    std::fs::write(workspace.folder().join("plots/__pycache__/x.pyc"), b"x").unwrap();
    let changed = workspace.changes();
    assert_eq!(changed.iter().map(|file| (file.name.as_str(), file.origin)).collect::<Vec<_>>(), [("a.txt", Origin::Given), ("plots/c.png", Origin::Made)]);
    assert_eq!(changed[0].note, "from the person");
    assert_eq!(workspace.files().len(), 2);
    std::fs::remove_file(workspace.folder().join("a.txt")).unwrap();
    assert!(workspace.changes().is_empty());
    assert_eq!(kept_list(&workspace), workspace.files(), "what is gone is not on the list that is kept either");
    std::fs::remove_dir_all(workspace.folder()).unwrap();
    assert!(workspace.changes().is_empty() && workspace.is_empty(), "with the folder all of them are gone");
}

#[cfg(unix)]
#[test]
fn a_file_in_a_folder_that_cannot_be_read_now_is_not_taken_for_gone() {
    use std::os::unix::fs::PermissionsExt;
    let mode = |path: &Path, mode: u32| std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
    let (_folder, workspace) = workspace();
    for name in ["out/a.txt", "outer.txt", "b.txt"] {
        workspace.write(name, b"x", Origin::Saved, "from a page").unwrap();
    }
    std::fs::remove_file(workspace.folder().join("b.txt")).unwrap();
    let names = || workspace.files().into_iter().map(|file| (file.name, file.note)).collect::<Vec<_>>();
    let kept = |name: &str| (name.to_owned(), "from a page".to_owned());
    mode(&workspace.folder().join("out"), 0);
    assert!(workspace.changes().is_empty());
    assert_eq!(names(), [kept("out/a.txt"), kept("outer.txt")]);
    mode(&workspace.folder().join("out"), 0o700);
    mode(workspace.folder(), 0);
    assert!(workspace.changes().is_empty());
    assert_eq!(names(), [kept("out/a.txt"), kept("outer.txt")]);
    mode(workspace.folder(), 0o700);
    assert!(workspace.changes().is_empty(), "nothing was changed");
}

#[test]
fn the_files_are_there_when_the_chat_is_opened_again_and_without_their_list() {
    let (_folder, workspace) = workspace();
    workspace.write("a.txt", b"one", Origin::Saved, "from a page").unwrap();
    let again = Workspace::open(workspace.folder());
    assert_eq!(again.files(), workspace.files());
    std::fs::remove_file(workspace.folder().join(LIST)).unwrap();
    let without = Workspace::open(workspace.folder()).files();
    assert_eq!((without.len(), without[0].name.as_str(), without[0].origin), (1, "a.txt", Origin::Made));
    let none = Workspace::open(workspace.folder().join("never made"));
    assert!(none.is_empty() && none.table().is_empty() && !none.folder().exists(), "no folder is made for no file");
}

#[test]
fn runs_that_work_at_the_same_time_share_the_files() {
    let (_folder, workspace) = workspace();
    std::thread::scope(|scope| {
        for worker in 0..8 {
            let workspace = workspace.clone();
            scope.spawn(move || {
                for number in 0..5 {
                    workspace.write(&format!("w{worker}/{number}.txt"), b"x", Origin::Made, "").unwrap();
                }
            });
        }
    });
    assert_eq!(workspace.files().len(), 40);
    assert_eq!(Workspace::open(workspace.folder()).files().len(), 40);
    workspace.write("last.txt", b"x", Origin::Made, "").unwrap();
    let (table, first) = (workspace.table(), workspace.files()[0].name.clone());
    assert!(table.starts_with("- 1 earlier files, which the files tool lists\n") && table.contains("last.txt") && !table.contains(&first));
    assert_eq!(table.lines().count(), 1 + SHOWN);
    // Whoever checks the work of the run is told of the same ones.
    let told = shown(Some(&workspace));
    assert!(told.contains("last.txt") && !told.contains(&first) && told.matches("made in this chat\"").count() == SHOWN, "{told}");
}

#[test]
fn nothing_is_told_of_files_where_there_are_none() {
    let (_folder, workspace) = workspace();
    assert_eq!([listed(None), listed(Some(&workspace)), shown(None), shown(Some(&workspace))], ["", "", "", ""]);
    workspace.write("cv.txt", b"x", Origin::Given, "").unwrap();
    assert!(listed(Some(&workspace)).ends_with(":\n- cv.txt — text, 1 bytes, given by the person\n"));
    assert_eq!(shown(Some(&workspace)), "", "what the person gave is no work of the run's");
}

#[test]
fn a_size_is_said_as_a_person_says_it() {
    assert_eq!([size(12), size(1_001), size(84_000), size(3_240_000), size(2_000_000_000)], ["12 bytes", "2 KB", "84 KB", "3.2 MB", "2.0 GB"]);
}

#[test]
fn the_other_files_are_not_held_up_while_a_large_one_is_taken_in() {
    let (folder, workspace) = workspace();
    // A disk keeps the empty part of such a file without room for it, and reads it as any other.
    let large = folder.path().join("large.bin");
    std::fs::File::create(&large).unwrap().set_len(600 << 20).unwrap();
    let given = workspace.give(&large).unwrap();
    // The same file again is compared with the one there to its end. A busy computer may hold the one who asks for the list as well,
    // but not each time.
    let held = || {
        let taking = std::time::Instant::now();
        let (again, waited) = std::thread::scope(|scope| {
            let again = scope.spawn(|| workspace.give(&large).unwrap());
            let mut waited = std::time::Duration::ZERO;
            while !again.is_finished() {
                let asked = std::time::Instant::now();
                assert_eq!(workspace.files().len(), 1);
                waited = waited.max(asked.elapsed());
            }
            (again.join().unwrap(), waited)
        });
        assert_eq!(again, given);
        waited >= taking.elapsed() / 3
    };
    assert!(!(0..5).all(|_| held()), "the list was held for most of the time the file took");
    assert_eq!(std::fs::read_dir(workspace.folder()).unwrap().count(), 2, "the file and the list");
}
