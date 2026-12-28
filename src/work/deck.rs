//! A presentation made of words: slides written in Markdown, or given as a list, as a PowerPoint file. It is made for whoever goes on
//! with it: the words stand in the boxes of its layouts, a slide says its points, and what the speaker says is in the notes.

mod read;
mod write;

pub(crate) use read::{Line, Mark, SHAPES, Slide, slides};

pub(crate) const KIND: &str = "application/vnd.openxmlformats-officedocument.presentationml.presentation";

/// The slides that `markdown` holds, as the bytes of a PowerPoint file (`SHAPES` says how they are written).
pub(crate) fn pptx(title: &str, markdown: &str) -> Result<Vec<u8>, String> {
    slides(Some(&markdown.into())).map(|slides| written(title, &slides))
}

/// The same of slides that were read already.
pub(crate) fn written(title: &str, slides: &[Slide]) -> Vec<u8> {
    write::packed(title, slides)
}

#[cfg(test)]
mod tests;
