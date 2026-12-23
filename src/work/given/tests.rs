use super::*;

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n one picture";

struct Desk {
    folder: tempfile::TempDir,
    files: Workspace,
}

impl Desk {
    fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let files = Workspace::open(folder.path().join("chat"));
        Self { folder, files }
    }

    /// A file of the person's.
    fn file(&self, name: &str, bytes: &[u8]) -> Handed {
        let path = self.folder.path().join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, bytes).unwrap();
        Handed::File(path)
    }

    fn names(&self) -> Vec<String> {
        self.files.files().into_iter().map(|file| file.name).collect()
    }
}

fn picture(bytes: &[u8]) -> Handed {
    Handed::Bytes { name: "Picture.png".into(), bytes: bytes.into() }
}

#[test]
fn a_look_says_what_it_is_and_how_large_or_why_it_cannot_be_handed_over() {
    let desk = Desk::new();
    let (kind, bytes) = desk.file("Plan.PDF", b"%PDF-1.7 plan").look().unwrap();
    assert_eq!((kind.called, kind.media, bytes), ("PDF", "application/pdf", 13));
    assert_eq!(desk.file("empty", b"").look().unwrap().0.called, "empty file");
    let (kind, bytes) = picture(PNG).look().unwrap();
    assert_eq!((kind.called, bytes), ("PNG picture", PNG.len() as u64));
    assert_eq!(Handed::File(desk.folder.path().join("none.txt")).look(), Err(Unfit::Gone));
    assert_eq!(Handed::File(desk.folder.path().to_owned()).look(), Err(Unfit::Folder));
    #[cfg(unix)]
    assert_eq!(Handed::File("/dev/null".into()).look(), Err(Unfit::Unreadable), "a device has no end to read to");
    assert!(!desk.files.folder().exists(), "a look keeps nothing");
}

#[cfg(unix)]
#[test]
fn a_file_the_person_may_not_read_is_said_to_be_one() {
    use std::os::unix::fs::PermissionsExt;
    let desk = Desk::new();
    let handed = desk.file("locked.txt", b"words");
    let Handed::File(path) = &handed else { unreachable!() };
    fs::set_permissions(path, fs::Permissions::from_mode(0o000)).unwrap();
    // Whoever runs the tests as the computer's keeper may read every file.
    if File::open(path).is_err() {
        assert_eq!(handed.look(), Err(Unfit::Unreadable));
        assert_eq!(desk.files.take(std::slice::from_ref(&handed)), Err((0, Unfit::Unreadable)));
    }
}

#[test]
fn everything_handed_over_is_taken_in_and_let_go_of_again() {
    let desk = Desk::new();
    let had = desk.files.take(&[desk.file("cv.txt", b"Ada")]).unwrap();
    let taken = desk.files.take(&[desk.file("cv.txt", b"Ada"), desk.file("old/cv.txt", b"Bob"), picture(PNG)]).unwrap();
    assert_eq!(taken.iter().map(|one| (one.file.name.as_str(), one.new)).collect::<Vec<_>>(), [("cv.txt", false), ("cv (2).txt", true), ("Picture.png", true)]);
    assert!(taken.iter().all(|one| one.file.origin == Origin::Given));
    assert_eq!(fs::read(desk.files.path("cv (2).txt").unwrap()).unwrap(), b"Bob");
    desk.files.put_back(&taken);
    assert_eq!(desk.names(), ["cv.txt"], "what the chat had before stays");
    let kept: Vec<WorkFile> = serde_json::from_slice(&fs::read(desk.files.folder().join(LIST)).unwrap()).unwrap();
    assert_eq!(kept, desk.files.files());
    desk.files.put_back(&had);
    assert!(!desk.files.folder().exists(), "a chat with no file has no folder");
}

#[test]
fn when_one_cannot_be_taken_none_is() {
    let desk = Desk::new();
    let (one, folder) = (desk.file("one.txt", b"1"), Handed::File(desk.folder.path().to_owned()));
    assert_eq!(desk.files.take(&[one.clone(), folder]), Err((1, Unfit::Folder)));
    assert_eq!(desk.files.take(&[one.clone(), Handed::File("/no/such/file".into())]), Err((1, Unfit::Gone)));
    assert!(!desk.files.folder().exists());
    // The chat's folder cannot be made where a file is.
    let Handed::File(path) = &one else { unreachable!() };
    assert_eq!(Workspace::open(path.join("chat")).take(&[picture(PNG)]), Err((0, Unfit::Unkept)));
    assert_eq!(Workspace::open(path.join("chat")).take(&[one.clone()]), Err((0, Unfit::Unkept)));
}

/// The second is found missing only when its turn comes: what was copied before it is let go of.
#[test]
fn what_was_copied_before_the_one_that_failed_is_gone_too() {
    let desk = Desk::new();
    // A name the disk cannot take in the chat's folder fails at the copy, after the first was copied.
    let unnamed = Handed::Bytes { name: "..".into(), bytes: PNG.into() };
    assert_eq!(desk.files.take(&[desk.file("one.txt", b"1"), unnamed]), Err((1, Unfit::Unkept)));
    assert!(desk.files.is_empty() && !desk.files.folder().exists());
}

#[test]
fn the_same_twice_is_one_file() {
    let desk = Desk::new();
    let taken = desk.files.take(&[picture(PNG), picture(PNG), desk.file("a.txt", b"a"), desk.file("copy/a.txt", b"a")]).unwrap();
    assert_eq!(named(&taken.iter().map(|one| one.file.clone()).collect::<Vec<_>>()), "Picture.png, a.txt");
    assert_eq!(desk.files.take(&[picture(b"\x89PNG\r\n\x1a\n another one")]).unwrap()[0].file.name, "Picture (2).png");
}

#[test]
fn the_names_of_the_files_alone_are_no_words_of_the_persons() {
    let desk = Desk::new();
    let files: Vec<WorkFile> = desk.files.take(&[desk.file("cv.txt", b"Ada"), picture(PNG)]).unwrap().into_iter().map(|one| one.file).collect();
    assert_eq!(named(&files), "cv.txt, Picture.png");
    assert_eq!(own_words("cv.txt, Picture.png", &files), "");
    assert_eq!(own_words("cv.txt, Picture.png\n\nThe person gave these open tabs", &files), "The person gave these open tabs");
    assert_eq!(own_words("cv.txt, Picture.png are mine", &files), "cv.txt, Picture.png are mine");
    assert_eq!(own_words("Send it", &files), "Send it");
    assert_eq!(own_words("Send it", &[]), "Send it");
}
