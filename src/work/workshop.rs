//! What a platform does with files that the harness cannot do alone: opening a PDF, drawing a page of a document, printing
//! a web page, writing a Word file, running a program. Each platform gives what it has (`RunHost::workshop`), and the run is
//! told of what is there and of nothing else.

use std::{
    path::Path,
    sync::{Arc, atomic::AtomicBool},
    time::Duration,
};

/// Said of what the platform does not do.
const NOT_HERE: &str = "This device cannot do that.";

/// A document as the platform's reader gives it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Document {
    /// All its words, page after page.
    pub words: String,
    pub pages: usize,
}

/// A program to run on the files.
#[derive(Clone, Debug)]
pub struct Program<'a> {
    pub source: &'a str,
    /// The folder where it runs, with a copy of every file of the chat, made for this program alone: what it reads and writes is
    /// there. Once it has ended, nothing of it goes on, and whatever it left there can be read, moved and removed.
    pub folder: &'a Path,
    /// How long it may go on: a program that waits for what never comes would hold the run.
    pub wait: Duration,
    /// Set when the person stops the run: the program is ended with it.
    pub stopped: Arc<AtomicBool>,
}

/// How a program ended.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Ran {
    /// What it printed, its errors with it, in the order they came.
    pub said: String,
    pub end: End,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum End {
    #[default]
    Done,
    /// It broke off. What it printed says why.
    Failed,
    /// It was stopped at the end of its time.
    TimedOut,
    /// It was stopped with the run, by the person.
    Stopped,
}

/// What a platform does.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Offers {
    /// Opens documents: PDF, and old Word files and RTF where it can.
    pub reads: bool,
    /// Draws a page of a document, and a picture of a kind few programs take, as a PNG.
    pub draws: bool,
    /// Prints a web page as a PDF.
    pub prints: bool,
    /// Writes a web page as these kinds of document, by the ends of their names, and one of them as a web page.
    pub writes: Vec<String>,
    /// What runs programs, as the run is told of it: its version and the packages it has. None when nothing does.
    pub python: Option<String>,
}

/// The platform's programs for files.
pub trait Workshop: Send + Sync {
    fn offers(&self) -> Offers {
        Offers::default()
    }

    /// The words of a document.
    fn read(&self, _document: &Path) -> Result<Document, String> {
        Err(NOT_HERE.into())
    }

    /// The page of a document, counted from 1, or a picture, as a PNG.
    fn draw(&self, _file: &Path, _page: usize) -> Result<Vec<u8>, String> {
        Err(NOT_HERE.into())
    }

    /// Prints the web page kept at `page` to `pdf`. The files it names beside it are drawn with it; nothing comes from the
    /// network. Gives what the page names that could not be drawn.
    fn print(&self, _page: &Path, _pdf: &Path) -> Result<Vec<String>, String> {
        Err(NOT_HERE.into())
    }

    /// Writes the document at `from` as the kind the end of `to` says.
    fn rewrite(&self, _from: &Path, _to: &Path) -> Result<(), String> {
        Err(NOT_HERE.into())
    }

    /// Runs a program. What it does may come from a page's words, so the platform holds it to its folder: no network, nothing of
    /// the person's, no other program. An `Err` says why it could not be run at all.
    fn run(&self, _program: &Program<'_>) -> Result<Ran, String> {
        Err(NOT_HERE.into())
    }
}

/// A platform that does nothing with files.
pub(crate) struct Nothing;

impl Workshop for Nothing {}
