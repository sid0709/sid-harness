//! A picture of the run's page kept as a file of the chat (`Kind::Capture`): evidence of what the page showed, or what the
//! person asked to have. The platform gives the picture; what of the page it holds, what is painted over in it, what it is
//! called and what is said of it are the same on every platform.

use serde_json::{Value, json};

use super::Tab;
use crate::{
    action::Action,
    browse::{PageId, Shot},
    secrets::{PageBox, cover},
    tools::clock,
    work::{Origin, extension},
};

/// The longest page drawn whole in one picture, in CSS pixels: a longer one is kept to here, and its PDF holds all of it.
const LONGEST: f64 = 15_000.0;
/// What is kept around a part of the page, in CSS pixels: a text cut at its very letters reads badly.
const AROUND: f64 = 8.0;
/// The most letters of a page's title that name a picture of it.
const NAMED: usize = 80;

const NO_FILES: &str = "this run has no folder to keep files in";
const PRIVATE_ON_PAGE: &str = "the page shows a private detail that was typed for the person, which cannot be covered in a PDF: keep it as a .png, where it is covered";

/// What the end of a name asks for.
#[derive(Clone, Copy, PartialEq)]
enum Form {
    Jpeg,
    Png,
    Pdf,
}

impl Tab {
    /// Keeps a picture of the page, as it is now, as a file of the chat, and says what it is called and what it holds. A file of
    /// that name stays: the new one gets a name beside it, since two pictures are two pieces of evidence.
    pub(super) fn keep_picture(&mut self, action: &Action, name: &str, whole: bool, state: &Value) -> Result<String, String> {
        let files = self.files.clone().ok_or_else(|| NO_FILES.to_owned())?;
        let (form, name) = named(name, state);
        self.hide_cursor();
        let page = Page::of(state)?;
        let hidden = self.hidden(state["url"].as_str().unwrap_or_default());
        let (bytes, holds) = match form {
            Form::Pdf if hidden.is_empty() => (self.page.shot(Shot::Print)?, "the page as it prints".to_owned()),
            Form::Pdf => return Err(PRIVATE_ON_PAGE.into()),
            _ => {
                let (area, holds) = match &action.target {
                    Some(target) => (page.part(&self.page.script(PageId::Run, "box", json!(target.id))?)?, "that part of the page".to_owned()),
                    None if whole && page.height > LONGEST => (page.top(LONGEST), format!("the first {LONGEST:.0} of the page's {:.0} pixels: a name that ends in .pdf keeps all of it", page.height)),
                    None if whole => (page.top(page.height), "the whole page".to_owned()),
                    None => (page.shown, "what shows of the page".to_owned()),
                };
                let drawn = self.drawn(area, page.shown, holds)?;
                (cover(&drawn.picture, drawn.of, drawn.kept, &hidden, form == Form::Png)?, drawn.holds)
            }
        };
        let at = clock::local_now();
        let title = state["title"].as_str().unwrap_or_default().trim();
        let note = format!(
            "{holds} {:?} at {}, {:04}-{:02}-{:02} {:02}:{:02}",
            title,
            state["url"].as_str().unwrap_or_default(),
            at.year(),
            u8::from(at.month()),
            at.day(),
            at.hour(),
            at.minute()
        );
        let kept = files.add(&name, &bytes, Origin::Picture, &note)?;
        Ok(format!("kept as {:?}: {holds}", kept.name))
    }

    /// The picture of `area`. What shows already is cut from the picture of what shows, which asks nothing of the page: to draw
    /// more, a browser lays the page out anew for a moment, and one that cannot gives what shows, which is said.
    fn drawn(&self, area: PageBox, shown: PageBox, holds: String) -> Result<Drawn, String> {
        if within(area, shown) {
            return Ok(Drawn { picture: self.page.picture(PageId::Run)?, of: shown, kept: area, holds });
        }
        match self.page.shot(Shot::Part { x: area.x, y: area.y, w: area.w, h: area.h }) {
            Ok(picture) => Ok(Drawn { picture, of: area, kept: area, holds }),
            Err(error) => {
                let holds = format!("only what shows of the page, and not {holds} ({})", error.message);
                Ok(Drawn { picture: self.page.picture(PageId::Run)?, of: shown, kept: shown, holds })
            }
        }
    }

    /// The boxes of the page at `url` where a private value typed for the person may show: those the last look found, and the
    /// fields typed into since.
    fn hidden(&self, url: &str) -> Vec<PageBox> {
        let mut boxes = self.shown_private.clone();
        for typed in self.secrets.typed_on(url) {
            if !boxes.contains(&typed) {
                boxes.push(typed);
            }
        }
        boxes
    }
}

/// A picture the browser drew: the part of the page it is of, the part of that to be kept, and what that is in words.
struct Drawn {
    picture: Vec<u8>,
    of: PageBox,
    kept: PageBox,
    holds: String,
}

/// Whether `inner` is a part of `outer`, to half a pixel.
fn within(inner: PageBox, outer: PageBox) -> bool {
    inner.x >= outer.x - 0.5
        && inner.y >= outer.y - 0.5
        && inner.x + inner.w <= outer.x + outer.w + 0.5
        && inner.y + inner.h <= outer.y + outer.h + 0.5
}

/// The page as it was just measured, in CSS pixels.
struct Page {
    /// The part of it that shows.
    shown: PageBox,
    width: f64,
    height: f64,
}

impl Page {
    fn of(state: &Value) -> Result<Self, String> {
        let number = |key: &str| state["viewport"][key].as_f64().filter(|value| value.is_finite());
        let (Some(w), Some(h)) = (number("width"), number("height")) else {
            return Err("the page has no size now".into());
        };
        Ok(Self {
            shown: PageBox { x: number("scrollX").unwrap_or(0.0), y: number("scrollY").unwrap_or(0.0), w, h },
            width: number("pageWidth").unwrap_or(w).max(w),
            height: number("pageHeight").unwrap_or(h).max(h),
        })
    }

    /// The page from its top, down to `height`.
    fn top(&self, height: f64) -> PageBox {
        PageBox { x: 0.0, y: 0.0, w: self.width, h: height }
    }

    /// The part of the page a node covers, by the node's box on the screen.
    fn part(&self, found: &Value) -> Result<PageBox, String> {
        let number = |key: &str| found[key].as_f64().filter(|value| value.is_finite());
        let (Some(x), Some(y), Some(w), Some(h)) = (number("x"), number("y"), number("w"), number("h")) else {
            return Err("that part is no longer on the page".into());
        };
        if w < 1.0 || h < 1.0 {
            return Err("that part of the page shows nothing to keep a picture of".into());
        }
        let (left, top) = ((x + self.shown.x - AROUND).max(0.0), (y + self.shown.y - AROUND).max(0.0));
        let (right, bottom) = ((x + self.shown.x + w + AROUND).min(self.width), (y + self.shown.y + h + AROUND).min(self.height).min(top + LONGEST));
        if right - left < 1.0 || bottom - top < 1.0 {
            return Err("that part is not on the page as it is laid out now".into());
        }
        Ok(PageBox { x: left, y: top, w: right - left, h: bottom - top })
    }
}

/// The kind of file a name asks for, and the name whole: named after the page when none was given, and a `.jpg` when its end
/// says no kind of picture.
fn named(name: &str, state: &Value) -> (Form, String) {
    let name = name.trim();
    match extension(name).as_str() {
        "png" => return (Form::Png, name.to_owned()),
        "jpg" | "jpeg" => return (Form::Jpeg, name.to_owned()),
        "pdf" => return (Form::Pdf, name.to_owned()),
        _ => {}
    }
    let title: String = state["title"].as_str().unwrap_or_default().replace(['/', '\\'], " ").chars().take(NAMED).collect();
    let stem = [name, title.trim(), "page"].into_iter().find(|stem| !stem.is_empty()).unwrap_or("page");
    (Form::Jpeg, format!("{stem}.jpg"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(x: f64, y: f64, w: f64, h: f64) -> PageBox {
        PageBox { x, y, w, h }
    }

    #[test]
    fn a_part_shows_when_no_side_of_it_is_out_of_sight() {
        let shown = at(100., 200., 800., 600.);
        for (part, shows) in [
            (at(100., 200., 800., 600.), true),
            (at(99.6, 199.6, 800.8, 600.8), true),
            (at(300., 400., 10., 10.), true),
            (at(99., 300., 50., 50.), false),
            (at(300., 199., 50., 50.), false),
            (at(860., 300., 41., 50.), false),
            (at(300., 760., 50., 41.), false),
        ] {
            assert_eq!(within(part, shown), shows, "{part:?}");
        }
    }

    /// A page 1,000 wide and 40,000 long that shows 800 by 600 of itself, moved 100 to the side and 200 down.
    fn page() -> Page {
        Page::of(&json!({"viewport": {"width": 800, "height": 600, "scrollX": 100, "scrollY": 200, "pageWidth": 1000, "pageHeight": 40_000}})).unwrap()
    }

    #[test]
    fn a_part_is_where_it_stands_on_the_page_with_a_little_around_it() {
        let part = |x: f64, y: f64, w: f64, h: f64| page().part(&json!({"x": x, "y": y, "w": w, "h": h}));
        assert_eq!(part(50., 60., 300., 40.), Ok(at(142., 252., 316., 56.)));
        // No further than the page goes, and no longer than a picture can be.
        assert_eq!(part(-98., -197., 50., 20.), Ok(at(0., 0., 60., 31.)));
        assert_eq!(part(600., 60., 400., 40.), Ok(at(692., 252., 308., 56.)));
        assert_eq!(part(50., 60., 300., 30_000.), Ok(at(142., 252., 316., LONGEST)));
        assert_eq!(part(50., 39_700., 300., 300.), Ok(at(142., 39_892., 316., 108.)));
        for nothing in [part(50., 60., 0.5, 40.), part(50., 60., 300., 0.)] {
            assert_eq!(nothing.unwrap_err(), "that part of the page shows nothing to keep a picture of");
        }
        for beyond in [part(950., 60., 300., 40.), part(-500., 60., 300., 40.), part(50., 39_900., 300., 40.), part(50., -400., 300., 40.)] {
            assert_eq!(beyond.unwrap_err(), "that part is not on the page as it is laid out now");
        }
        assert_eq!(page().part(&json!({"x": 1, "y": 1, "w": 5})).unwrap_err(), "that part is no longer on the page");
    }

    #[test]
    fn a_page_that_says_less_than_it_shows_is_as_large_as_what_shows() {
        let page = Page::of(&json!({"viewport": {"width": 800, "height": 600, "pageWidth": 10, "pageHeight": 0}})).unwrap();
        assert_eq!((page.shown, page.width, page.height), (at(0., 0., 800., 600.), 800., 600.));
        assert!(Page::of(&json!({"viewport": {"width": 800}})).is_err());
    }
}
