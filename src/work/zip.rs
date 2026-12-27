//! A zip archive in memory: what Word, Excel and PowerPoint files, OpenDocument files and e-books are made of, and what
//! an archive the person hands over is. Read by its central directory, and written for the documents the harness makes.

use miniz_oxide::{deflate::compress_to_vec, inflate::decompress_to_vec_with_limit};

use super::text;

const END: &[u8] = b"PK\x05\x06";
const ENTRY: &[u8] = b"PK\x01\x02";
const LOCAL: &[u8] = b"PK\x03\x04";
/// How far from the end of the file the directory's end may be: its own size and the longest comment.
const END_WITHIN: usize = 22 + 65_535;
/// The most one entry may unpack to. An archive says how large its entries are, and a small one can say anything: this is
/// what keeps one from filling the memory, and is far more than a document holds.
const MAX_ENTRY: usize = 1 << 30;

const STORED: u16 = 0;
const DEFLATED: u16 = 8;

pub(crate) struct Zip<'a> {
    bytes: &'a [u8],
    entries: Vec<Entry>,
}

struct Entry {
    name: String,
    method: u16,
    locked: bool,
    packed: usize,
    size: usize,
    at: usize,
}

fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?))
}

fn u32_at(bytes: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?) as usize)
}

impl<'a> Zip<'a> {
    pub(crate) fn open(bytes: &'a [u8]) -> Result<Self, String> {
        Self::directory(bytes).ok_or_else(|| "The archive cannot be read: its list of files is damaged or missing.".to_string())
    }

    fn directory(bytes: &'a [u8]) -> Option<Self> {
        let from = bytes.len().saturating_sub(END_WITHIN);
        let end = from + bytes[from..].windows(END.len()).rposition(|window| window == END)?;
        let count = u16_at(bytes, end + 10)?;
        let mut at = u32_at(bytes, end + 16)?;
        let mut entries = Vec::with_capacity(usize::from(count));
        let mut names: Vec<&[u8]> = Vec::with_capacity(usize::from(count));
        for _ in 0..count {
            if bytes.get(at..at + 4)? != ENTRY {
                return None;
            }
            let (name, extra, comment) = (usize::from(u16_at(bytes, at + 28)?), usize::from(u16_at(bytes, at + 30)?), usize::from(u16_at(bytes, at + 32)?));
            names.push(bytes.get(at + 46..at + 46 + name)?);
            entries.push(Entry {
                name: String::new(),
                locked: u16_at(bytes, at + 8)? & 1 == 1,
                method: u16_at(bytes, at + 10)?,
                packed: u32_at(bytes, at + 20)?,
                size: u32_at(bytes, at + 24)?,
                at: u32_at(bytes, at + 42)?,
            });
            at += 46 + name + extra + comment;
        }
        for (entry, name) in entries.iter_mut().zip(read_names(&names)) {
            entry.name = name;
        }
        Some(Self { bytes, entries })
    }

    /// The names of the files in it, folders left out, in the order they are kept.
    pub(crate) fn names(&self) -> impl Iterator<Item = &str> {
        self.entries.iter().map(|entry| entry.name.as_str()).filter(|name| !name.ends_with('/'))
    }

    /// The name and the size of each file in it.
    pub(crate) fn sizes(&self) -> impl Iterator<Item = (&str, usize)> {
        self.entries.iter().filter(|entry| !entry.name.ends_with('/')).map(|entry| (entry.name.as_str(), entry.size))
    }

    pub(crate) fn holds(&self, name: &str) -> bool {
        self.entries.iter().any(|entry| entry.name == name)
    }

    pub(crate) fn read(&self, name: &str) -> Result<Vec<u8>, String> {
        let entry = self.entries.iter().find(|entry| entry.name == name).ok_or_else(|| format!("The archive holds no {name:?}."))?;
        if entry.locked {
            return Err(format!("{name:?} is locked with a password."));
        }
        if entry.size > MAX_ENTRY {
            return Err(format!("{name:?} says it unpacks to {} MB, which is too much to hold.", entry.size >> 20));
        }
        let damaged = || format!("{name:?} is damaged in the archive.");
        let header = self.bytes.get(entry.at..entry.at + 30).filter(|header| header.starts_with(LOCAL)).ok_or_else(damaged)?;
        let skip = 30 + usize::from(u16_at(header, 26).ok_or_else(damaged)?) + usize::from(u16_at(header, 28).ok_or_else(damaged)?);
        let from = entry.at + skip;
        let packed = self.bytes.get(from..from + entry.packed).ok_or_else(damaged)?;
        match entry.method {
            STORED => Ok(packed.to_vec()),
            DEFLATED => decompress_to_vec_with_limit(packed, entry.size.max(1)).map_err(|_| damaged()),
            other => Err(format!("{name:?} is packed in a way that is not read here (method {other}).")),
        }
    }

    /// The words of an entry kept as text, empty when it is not there.
    pub(crate) fn text(&self, name: &str) -> Result<String, String> {
        if !self.holds(name) {
            return Ok(String::new());
        }
        Ok(String::from_utf8_lossy(&self.read(name)?).into_owned())
    }
}

/// The names as they are read. Most archives keep them in UTF-8; one made on an older computer keeps them in the way its
/// language is written, and does not say which: the names that are no UTF-8 are read together, for more words tell it better.
fn read_names(names: &[&[u8]]) -> Vec<String> {
    let is_plain = |name: &&&[u8]| std::str::from_utf8(name).is_ok();
    let others = text::decode(&names.iter().filter(|name| !is_plain(name)).copied().collect::<Vec<_>>().join(&b'\n'));
    let mut others = others.split('\n');
    names.iter().map(|name| if is_plain(&name) { String::from_utf8_lossy(name).into_owned() } else { others.next().unwrap_or_default().to_owned() }).collect()
}

/// An archive of these files, in this order.
pub(crate) fn pack(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::new();
    let mut directory: Vec<u8> = Vec::new();
    for (name, bytes) in files {
        let at = out.len() as u32;
        let packed = compress_to_vec(bytes, 6);
        let (method, body): (u16, &[u8]) = if packed.len() < bytes.len() { (DEFLATED, &packed) } else { (STORED, bytes) };
        // What the entry of the directory and the header before the file both say: the version, the flags (names in UTF-8),
        // the way it is packed, its time (none), its checksum, its sizes and the length of its name.
        let mut said: Vec<u8> = Vec::new();
        for number in [20, 1 << 11, method, 0, 0x21] {
            said.extend(u16::to_le_bytes(number));
        }
        for number in [checksum(bytes), body.len() as u32, bytes.len() as u32] {
            said.extend(number.to_le_bytes());
        }
        said.extend((name.len() as u16).to_le_bytes());
        out.extend(LOCAL);
        out.extend(&said);
        out.extend([0, 0]);
        out.extend(name.as_bytes());
        out.extend(body);
        directory.extend(ENTRY);
        directory.extend(20u16.to_le_bytes());
        directory.extend(&said);
        directory.extend([0; 12]);
        directory.extend(at.to_le_bytes());
        directory.extend(name.as_bytes());
    }
    let (at, count) = (out.len() as u32, files.len() as u16);
    out.extend(&directory);
    out.extend(END);
    out.extend([0; 4]);
    out.extend(count.to_le_bytes());
    out.extend(count.to_le_bytes());
    out.extend((directory.len() as u32).to_le_bytes());
    out.extend(at.to_le_bytes());
    out.extend([0, 0]);
    out
}

/// The checksum a zip keeps of a file (CRC-32).
fn checksum(bytes: &[u8]) -> u32 {
    let mut sum = u32::MAX;
    for byte in bytes {
        sum ^= u32::from(*byte);
        for _ in 0..8 {
            sum = (sum >> 1) ^ (0xEDB8_8320 & (sum & 1).wrapping_neg());
        }
    }
    !sum
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_packed_is_read_back_and_the_checksum_is_the_known_one() {
        assert_eq!(checksum(b"123456789"), 0xCBF4_3926, "the check value every CRC-32 is known by");
        let long = "the same words again and again. ".repeat(400);
        let bytes = pack(&[("notes/one.txt", b"short"), ("two.txt", long.as_bytes()), ("empty", b"")]);
        assert!(bytes.len() < long.len() / 4, "what repeats is packed smaller");
        assert!(bytes.windows(5).any(|window| window == b"short"), "what packing would make longer is kept as it is");
        let zip = Zip::open(&bytes).unwrap();
        assert_eq!(zip.names().collect::<Vec<_>>(), ["notes/one.txt", "two.txt", "empty"]);
        assert_eq!(zip.read("notes/one.txt").unwrap(), b"short");
        assert_eq!(zip.read("two.txt").unwrap(), long.as_bytes());
        assert_eq!(zip.read("empty").unwrap(), b"");
        assert_eq!(zip.text("gone").unwrap(), "", "an entry that is not there has no words");
        assert!(zip.read("gone").is_err());
    }

    #[test]
    fn folders_are_no_files_and_why_an_entry_is_not_read_is_said() {
        let bytes = pack(&[("in/", b""), ("in/a.txt", b"one")]);
        let zip = Zip::open(&bytes).unwrap();
        assert_eq!((zip.names().collect::<Vec<_>>(), zip.sizes().collect::<Vec<_>>()), (vec!["in/a.txt"], vec![("in/a.txt", 3)]));
        // The flag of a lock, another way of packing, and a size that nobody could hold, in the list of the files.
        for (at, bytes_there, why) in [(8, &[1u8, 8][..], "is locked with a password"), (10, &[99, 0], "(method 99)"), (24, &[0, 0, 0, 0x50], "too much to hold")] {
            let mut bytes = pack(&[("a.txt", b"one")]);
            let entry = bytes.windows(4).rposition(|window| window == ENTRY).unwrap();
            bytes[entry + at..entry + at + bytes_there.len()].copy_from_slice(bytes_there);
            let said = Zip::open(&bytes).unwrap().read("a.txt").unwrap_err();
            assert!(said.starts_with("\"a.txt\"") && said.contains(why), "{said}");
        }
    }

    #[test]
    fn names_are_read_in_the_way_their_letters_were_written() {
        // Archives made on a Korean or a Japanese computer keep them in its own way of writing.
        for (way, names) in [(encoding_rs::EUC_KR, ["\u{C774}\u{B825}\u{C11C}/\u{C790}\u{AE30}\u{C18C}\u{AC1C}\u{C11C}.txt", "\u{C774}\u{B825}\u{C11C}/\u{ACBD}\u{B825}\u{AE30}\u{C220}\u{C11C}.txt"]), (encoding_rs::SHIFT_JIS, ["書類/りれきしょ.txt", "書類/おくりじょう.txt"])] {
            let mut bytes = pack(&[("A".repeat(24).as_str(), b"one"), ("B".repeat(24).as_str(), b"two")]);
            for (plain, name) in [b'A', b'B'].into_iter().zip(names) {
                let mut name = way.encode(name).0.into_owned();
                assert!(name.len() <= 24);
                name.resize(24, b'_');
                while let Some(at) = bytes.windows(24).position(|window| window == [plain; 24]) {
                    bytes[at..at + 24].copy_from_slice(&name);
                }
            }
            let zip = Zip::open(&bytes).unwrap();
            let read: Vec<&str> = zip.names().map(|name| name.trim_end_matches('_')).collect();
            assert_eq!(read, names);
            let all: Vec<Vec<u8>> = zip.names().map(|name| zip.read(name).unwrap()).collect();
            assert_eq!(all, [b"one", b"two"], "each by its own name");
        }
    }

    #[test]
    fn a_damaged_archive_is_said_to_be_and_never_panics() {
        let bytes = pack(&[("a.txt", &[7; 300]), ("b.txt", b"words that do not repeat")]);
        assert!(Zip::open(b"PK").is_err());
        assert!(Zip::open(&bytes[..bytes.len() - 30]).is_err(), "the end is missing");
        for at in 0..bytes.len() {
            for flip in [0xFF, 0x01] {
                let mut broken = bytes.clone();
                broken[at] ^= flip;
                if let Ok(zip) = Zip::open(&broken) {
                    let names: Vec<String> = zip.names().map(str::to_owned).collect();
                    for name in names {
                        let _ = zip.read(&name);
                    }
                }
            }
        }
    }

    #[test]
    fn an_entry_that_unpacks_to_more_than_it_says_is_refused() {
        let mut bytes = pack(&[("big.txt", &[0; 100_000])]);
        let at = bytes.windows(4).rposition(|window| window == ENTRY).unwrap();
        bytes[at + 24..at + 28].copy_from_slice(&10u32.to_le_bytes());
        assert!(Zip::open(&bytes).unwrap().read("big.txt").is_err());
    }
}
