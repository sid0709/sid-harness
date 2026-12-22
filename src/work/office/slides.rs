//! A PowerPoint file: the words of each slide in the order they are shown, with the speaker's notes under it.

use super::super::{
    markup::{Piece, attribute, new_line, xml},
    zip::Zip,
};

pub(super) fn words(zip: &Zip) -> Result<String, String> {
    let linked = super::links(zip, "ppt", "presentation.xml")?;
    let mut slides: Vec<String> = xml(&zip.text("ppt/presentation.xml")?)
        .filter_map(|piece| match piece {
            // Its own id, a number, stands before the id of the slide's file: the one that is linked is meant.
            Piece::Open { name: "sldId", attributes, .. } => linked.iter().find(|(id, _)| attributes.contains(&format!("\"{id}\""))).map(|(_, path)| path.clone()),
            _ => None,
        })
        .collect();
    if slides.is_empty() {
        slides = zip.names().filter(|name| name.starts_with("ppt/slides/slide") && name.ends_with(".xml")).map(str::to_owned).collect();
        slides.sort_by_key(|name| (name.len(), name.clone()));
    }
    let mut out = String::new();
    for (at, path) in slides.iter().enumerate() {
        out.push_str(&format!("\n## Slide {}\n", at + 1));
        out.push_str(&part(&zip.text(path)?));
        let name = path.rsplit('/').next().unwrap_or_default();
        let notes = super::links(zip, "ppt/slides", name)?.into_iter().find(|(_, path)| path.contains("notesSlide"));
        if let Some((_, path)) = notes {
            let said = part(&zip.text(&path)?);
            // The notes page holds the slide's number too, on a line of its own.
            let said: Vec<&str> = said.lines().filter(|line| line.trim().parse::<u32>().is_err() && !line.trim().is_empty()).collect();
            if !said.is_empty() {
                out.push_str(&format!("Notes: {}\n", said.join(" ")));
            }
        }
    }
    Ok(out)
}

fn part(text: &str) -> String {
    let mut out = String::new();
    let (mut words, mut cells) = (false, 0);
    for piece in xml(text) {
        match piece {
            Piece::Words(said) if words => out.push_str(&said),
            Piece::Words(_) => {}
            Piece::Open { name, attributes, closed } => match name {
                "t" => words = !closed,
                "p" if cells == 0 => new_line(&mut out),
                "br" => new_line(&mut out),
                "tr" => new_line(&mut out),
                "tc" if !closed => {
                    if !out.ends_with('\n') && !out.is_empty() {
                        out.push_str(" | ");
                    }
                    cells += 1;
                }
                // What a picture shows, when the person who made the slides wrote it down.
                "cNvPr" => {
                    if let Some(shown) = attribute(attributes, "descr").filter(|shown| !shown.trim().is_empty()) {
                        new_line(&mut out);
                        out.push_str(&format!("[picture: {}]\n", shown.trim()));
                    }
                }
                _ => {}
            },
            Piece::Close(name) => match name {
                "t" => words = false,
                "tc" => cells -= 1i32.min(cells),
                "p" if cells == 0 => new_line(&mut out),
                "tr" => new_line(&mut out),
                _ => {}
            },
        }
    }
    out
}
