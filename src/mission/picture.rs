//! A picture the person asks for ("draw a cat"), as the reference runner draws it: one call to the image model chosen
//! in the host's settings (OpenRouter's chat with an image output, or OpenAI's images API with an OpenAI key or a
//! server of the person's own), saved in the folder the host names. No page is opened. The host shows it (Sid's
//! desktop decodes it for its chat). Moved from Sid's desktop agent (`sidebar/agent/pictures.rs`) as it was.

use std::{
    fs,
    io::Write as _,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    time::SystemTime,
};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use zeroize::Zeroizing;

use crate::{
    model::clip_text,
    openrouter::{Transport, UreqTransport},
    words::phrase,
};

/// The most of an error's body told to the person.
const ERROR_CHARS: usize = 300;

/// Who draws: the provider's address, whether it is OpenAI's own (whose images API takes the request), and the key as
/// its header carries it.
pub struct Drawer {
    pub endpoint: String,
    pub openai: bool,
    pub bearer: Zeroizing<String>,
}

/// What came of asking for a picture: the words of the answer, and the picture, kept as a file.
pub struct Drawing {
    pub answer: String,
    pub path: PathBuf,
    pub bytes: Vec<u8>,
    /// What the provider says the picture cost, in dollars; nought when it says nothing.
    pub cost: f64,
}

struct Drawn {
    bytes: Vec<u8>,
    extension: &'static str,
    words: String,
}

pub fn draw(
    drawer: &Drawer,
    model: &str,
    request: &str,
    folder: &Path,
    cancelled: &AtomicBool,
) -> Result<Drawing, String> {
    let drawn = if drawer.openai {
        // OpenAI names its models without the vendor OpenRouter puts first.
        let model = model.strip_prefix("openai/").unwrap_or(model);
        let mut body = json!({"model": model, "prompt": request.trim(), "n": 1});
        if model.starts_with("dall-e") {
            body["response_format"] = json!("b64_json");
        }
        let answer = ask(drawer, "images/generations", &body)?;
        (read_images(&answer)?, cost_of(&answer))
    } else {
        let body = json!({
            "model": model,
            "messages": [{"role": "user", "content": request.trim()}],
            "modalities": ["image", "text"],
            "usage": {"include": true},
        });
        let answer = ask(drawer, "chat/completions", &body)?;
        (read(&answer)?, cost_of(&answer))
    };
    let (drawn, cost) = drawn;
    if cancelled.load(Ordering::Acquire) {
        return Err("Stopped.".into());
    }
    let path = save(&drawn, folder)?;
    let saved = phrase("The picture is saved as {}.", &[&path.display()]);
    let answer = match drawn.words.as_str() {
        "" => saved,
        words => format!("{words}\n\n{saved}"),
    };
    Ok(Drawing {
        answer,
        path,
        bytes: drawn.bytes,
        cost,
    })
}

/// What an answer says it cost: OpenRouter's `usage.cost`, which OpenAI's images API does not send.
fn cost_of(answer: &Value) -> f64 {
    answer["usage"]["cost"].as_f64().unwrap_or(0.)
}

/// One call to the provider's `path`, and its answer.
fn ask(drawer: &Drawer, path: &str, body: &Value) -> Result<Value, String> {
    let http = UreqTransport::default()
        .post(
            &format!("{}/{path}", drawer.endpoint),
            &drawer.bearer,
            body.to_string().as_bytes(),
        )
        .map_err(|error| format!("the image model could not be asked: {error}"))?;
    if !(200..300).contains(&http.status) {
        return Err(format!(
            "the image model answered {}: {}",
            http.status,
            clip_text(http.body.trim(), ERROR_CHARS)
        ));
    }
    serde_json::from_str(&http.body)
        .map_err(|error| format!("the image model's answer is not JSON: {error}"))
}

/// The picture of an answer from OpenAI's images API, with the prompt it was drawn from when
/// the model rewrote it.
fn read_images(answer: &Value) -> Result<Drawn, String> {
    let first = &answer["data"][0];
    let data = first["b64_json"]
        .as_str()
        .ok_or("the image model answered with no picture")?;
    let bytes = STANDARD
        .decode(data.trim())
        .map_err(|error| format!("the picture could not be read: {error}"))?;
    let extension = match answer["output_format"].as_str() {
        Some("jpeg") => "jpg",
        Some("webp") => "webp",
        _ => "png",
    };
    Ok(Drawn {
        bytes,
        extension,
        words: first["revised_prompt"]
            .as_str()
            .map(|prompt| crate::words::phrase("Drawn from: {}", &[&prompt.trim()]))
            .unwrap_or_default(),
    })
}

/// The first picture of an answer, as OpenRouter documents it or as a part of the message, with
/// the words beside it.
fn read(answer: &Value) -> Result<Drawn, String> {
    let message = &answer["choices"][0]["message"];
    let listed = message["images"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|image| image["image_url"]["url"].as_str());
    let parts = message["content"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|part| part["type"] == "image_url")
        .filter_map(|part| part["image_url"]["url"].as_str());
    let url = listed
        .chain(parts)
        .next()
        .ok_or("the image model answered with no picture")?;
    let (bytes, extension) = decode(url)?;
    let words = match &message["content"] {
        Value::String(text) => text.trim().to_owned(),
        Value::Array(parts) => parts
            .iter()
            .filter_map(|part| part["text"].as_str())
            .collect::<Vec<_>>()
            .join("\n")
            .trim()
            .to_owned(),
        _ => String::new(),
    };
    Ok(Drawn {
        bytes,
        extension,
        words,
    })
}

fn decode(url: &str) -> Result<(Vec<u8>, &'static str), String> {
    let (head, data) = url
        .split_once(',')
        .ok_or("the picture is not a data address")?;
    let kind = head
        .strip_prefix("data:image/")
        .and_then(|rest| rest.strip_suffix(";base64"))
        .ok_or("the picture is not a picture in base64")?;
    let extension = match kind {
        "jpeg" | "jpg" => "jpg",
        "webp" => "webp",
        "gif" => "gif",
        _ => "png",
    };
    let bytes = STANDARD
        .decode(data.trim())
        .map_err(|error| format!("the picture could not be read: {error}"))?;
    Ok((bytes, extension))
}

/// Saves the picture as "Sid <time>.<ext>" in `folder`.
fn save(drawn: &Drawn, folder: &Path) -> Result<PathBuf, String> {
    fs::create_dir_all(folder)
        .map_err(|error| format!("the download folder could not be made: {error}"))?;
    let stamp = crate::trace::rfc3339(SystemTime::now()).replace(':', ".");
    let path = folder.join(format!("Sid {stamp}.{}", drawn.extension));
    fs::File::create_new(&path)
        .and_then(|mut file| file.write_all(&drawn.bytes))
        .map_err(|error| format!("the picture could not be saved: {error}"))?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_is_read_from_either_shape_of_the_answer() {
        let data = STANDARD.encode([137u8, 80, 78, 71]);
        let images =
            json!({"created": 1, "data": [{"b64_json": data, "revised_prompt": "A grey cat"}]});
        let drawn = read_images(&images).unwrap();
        assert_eq!(
            (drawn.extension, drawn.words.as_str()),
            ("png", "Drawn from: A grey cat")
        );
        assert!(!drawn.bytes.is_empty());
        assert!(read_images(&json!({"data": []})).is_err());
        let documented = json!({"choices": [{"message": {"content": "A cat.", "images": [{"image_url": {"url": format!("data:image/png;base64,{data}")}}]}}]});
        let drawn = read(&documented).unwrap();
        assert_eq!(
            (
                drawn.bytes.as_slice(),
                drawn.extension,
                drawn.words.as_str()
            ),
            (&[137u8, 80, 78, 71][..], "png", "A cat.")
        );
        let parts = json!({"choices": [{"message": {"content": [{"type": "text", "text": "Here"}, {"type": "image_url", "image_url": {"url": format!("data:image/jpeg;base64,{data}")}}]}}]});
        assert_eq!(read(&parts).unwrap().extension, "jpg");
        assert!(read(&json!({"choices": [{"message": {"content": "I cannot draw."}}]})).is_err());
        let temp = tempfile::tempdir().unwrap();
        let path = save(&drawn, temp.path()).unwrap();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        assert!(
            name.starts_with("Sid 2") && name.ends_with(".png") && !name.contains(':'),
            "{name}"
        );
    }
}
