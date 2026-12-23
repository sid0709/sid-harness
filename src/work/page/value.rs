//! Lengths and colours as a style sheet writes them.

use super::css::{split, words};

/// Points to a CSS pixel, the unit pages are measured in.
pub(crate) const PIXEL: f32 = 0.75;

/// A length: in points, or as a part of what it is measured by (`50%`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Length {
    Points(f32),
    Part(f32),
}

impl Length {
    pub(crate) fn of(self, whole: f32) -> f32 {
        match self {
            Self::Points(points) => points,
            Self::Part(part) => part * whole,
        }
    }
}

/// How large the letters are that a length in `em` or `rem` is told by.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Letters {
    pub(crate) own: f32,
    pub(crate) page: f32,
}

/// A length, when the text is one.
pub(crate) fn length(text: &str, letters: Letters) -> Option<Length> {
    let text = text.trim().to_ascii_lowercase();
    if let Some(inside) = text.strip_prefix("calc(").and_then(|text| text.strip_suffix(')')) {
        return sum(inside, letters);
    }
    let end = text.find(|sign: char| !(sign.is_ascii_digit() || "+-.".contains(sign))).unwrap_or(text.len());
    let number: f32 = text[..end].parse().ok()?;
    let points = match text[end..].trim() {
        "px" => number * PIXEL,
        "pt" => number,
        "em" => number * letters.own,
        "rem" => number * letters.page,
        "ex" | "ch" => number * letters.own * 0.5,
        "in" => number * 72.,
        "cm" => number * 72. / 2.54,
        "mm" => number * 72. / 25.4,
        "q" => number * 72. / 101.6,
        "pc" => number * 12.,
        // The window is a sheet of paper here, without its margins.
        "vh" => number * 7.2,
        "vw" => return Some(Length::Part(number / 100.)),
        "%" => return Some(Length::Part(number / 100.)),
        "" if number == 0. => 0.,
        _ => return None,
    };
    Some(Length::Points(points))
}

/// `1in + 4px`: lengths of one kind put together. What mixes a part of the whole with a length is not known before the page is
/// laid out, and the part alone is taken.
fn sum(text: &str, letters: Letters) -> Option<Length> {
    let (mut points, mut part, mut sign) = (0., None, 1.);
    for word in words(text) {
        match word {
            "+" => sign = 1.,
            "-" => sign = -1.,
            word => match length(word, letters)? {
                Length::Points(more) => points += sign * more,
                Length::Part(more) => part = Some(part.unwrap_or(0.) + sign * more),
            },
        }
    }
    Some(part.map_or(Length::Points(points), Length::Part))
}

/// Red, green and blue.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Colour(pub(crate) [u8; 3]);

impl Colour {
    pub(crate) const BLACK: Self = Self([0; 3]);
    pub(crate) const WHITE: Self = Self([255; 3]);

    /// As a document writes it: `1F4E79`.
    pub(crate) fn hex(self) -> String {
        self.0.iter().map(|part| format!("{part:02X}")).collect()
    }

    /// The colour seen through this much of it, on white paper.
    fn through(self, whole: f32) -> Option<Self> {
        (whole > 0.02).then(|| Self(self.0.map(|part| (f32::from(part) * whole + 255. * (1. - whole)).round() as u8)))
    }
}

/// A colour, when the text is one: none within for one that is not seen (`transparent`). `own` is the colour of the words there.
pub(crate) fn colour(text: &str, own: Colour) -> Option<Option<Colour>> {
    let text = text.trim().to_ascii_lowercase();
    match text.as_str() {
        "transparent" => return Some(None),
        "currentcolor" => return Some(Some(own)),
        _ => {}
    }
    if let Some(hex) = text.strip_prefix('#') {
        return written(hex);
    }
    if let Some((kind, inside)) = text.strip_suffix(')').and_then(|text| text.split_once('(')) {
        let numbers: Vec<&str> = inside.split([',', '/', ' ']).filter(|word| !word.is_empty()).collect();
        let [one, two, three, rest @ ..] = numbers.as_slice() else { return None };
        let part = |text: &str| -> Option<f32> { text.strip_suffix('%').map_or_else(|| text.parse().ok(), |part| part.parse::<f32>().ok().map(|part| part / 100.)) };
        let whole = rest.first().map_or(Some(1.), |whole| part(whole))?.clamp(0., 1.);
        let colour = match kind {
            "rgb" | "rgba" => {
                let shade = |text: &str| part(text).map(|value| if text.ends_with('%') { value * 255. } else { value }.round().clamp(0., 255.) as u8);
                Colour([shade(one)?, shade(two)?, shade(three)?])
            }
            "hsl" | "hsla" => turned(one.trim_end_matches("deg").parse().ok()?, part(two)?, part(three)?),
            _ => return None,
        };
        return Some(colour.through(whole));
    }
    let mut names = NAMED.split_ascii_whitespace();
    while let (Some(name), Some(hex)) = (names.next(), names.next()) {
        if name == text {
            return written(hex);
        }
    }
    None
}

/// The first colour a value names, wherever it stands in it: of a border, or of a ground that goes from one to another.
pub(crate) fn any_colour(value: &str, own: Colour) -> Option<Option<Colour>> {
    words(value).into_iter().find_map(|word| {
        colour(word, own).or_else(|| {
            let (kind, inside) = word.split_once('(')?;
            let parts = kind.contains("gradient").then(|| split(inside.strip_suffix(')').unwrap_or(inside), ','))?;
            parts.into_iter().find_map(|part| any_colour(part, own))
        })
    })
}

fn written(hex: &str) -> Option<Option<Colour>> {
    let digits: Vec<u8> = hex.chars().map(|sign| sign.to_digit(16).map(|digit| digit as u8)).collect::<Option<_>>()?;
    let parts: Vec<u8> = match digits.len() {
        3 | 4 => digits.iter().map(|digit| digit * 17).collect(),
        6 | 8 => digits.chunks(2).map(|two| two[0] * 16 + two[1]).collect(),
        _ => return None,
    };
    let whole = parts.get(3).map_or(1., |whole| f32::from(*whole) / 255.);
    Some(Colour([parts[0], parts[1], parts[2]]).through(whole))
}

/// The colour at an angle of the wheel, by how full and how light it is.
fn turned(angle: f32, full: f32, light: f32) -> Colour {
    let reach = full * light.min(1. - light);
    let shade = |from: f32| {
        let at = (from + angle.rem_euclid(360.) / 30.) % 12.;
        ((light - reach * (at - 3.).min(9. - at).clamp(-1., 1.)) * 255.).round().clamp(0., 255.) as u8
    };
    Colour([shade(0.), shade(8.), shade(4.)])
}

/// The colours that have names.
const NAMED: &str = "black 000000 silver c0c0c0 gray 808080 grey 808080 white ffffff maroon 800000 red ff0000 purple 800080 fuchsia ff00ff magenta ff00ff \
    green 008000 lime 00ff00 olive 808000 yellow ffff00 navy 000080 blue 0000ff teal 008080 aqua 00ffff cyan 00ffff orange ffa500 aliceblue f0f8ff \
    antiquewhite faebd7 aquamarine 7fffd4 azure f0ffff beige f5f5dc bisque ffe4c4 blanchedalmond ffebcd blueviolet 8a2be2 brown a52a2a burlywood deb887 \
    cadetblue 5f9ea0 chartreuse 7fff00 chocolate d2691e coral ff7f50 cornflowerblue 6495ed cornsilk fff8dc crimson dc143c darkblue 00008b darkcyan 008b8b \
    darkgoldenrod b8860b darkgray a9a9a9 darkgrey a9a9a9 darkgreen 006400 darkkhaki bdb76b darkmagenta 8b008b darkolivegreen 556b2f darkorange ff8c00 \
    darkorchid 9932cc darkred 8b0000 darksalmon e9967a darkseagreen 8fbc8f darkslateblue 483d8b darkslategray 2f4f4f darkslategrey 2f4f4f darkturquoise 00ced1 \
    darkviolet 9400d3 deeppink ff1493 deepskyblue 00bfff dimgray 696969 dimgrey 696969 dodgerblue 1e90ff firebrick b22222 floralwhite fffaf0 forestgreen 228b22 \
    gainsboro dcdcdc ghostwhite f8f8ff gold ffd700 goldenrod daa520 greenyellow adff2f honeydew f0fff0 hotpink ff69b4 indianred cd5c5c indigo 4b0082 ivory fffff0 \
    khaki f0e68c lavender e6e6fa lavenderblush fff0f5 lawngreen 7cfc00 lemonchiffon fffacd lightblue add8e6 lightcoral f08080 lightcyan e0ffff \
    lightgoldenrodyellow fafad2 lightgray d3d3d3 lightgrey d3d3d3 lightgreen 90ee90 lightpink ffb6c1 lightsalmon ffa07a lightseagreen 20b2aa lightskyblue 87cefa \
    lightslategray 778899 lightslategrey 778899 lightsteelblue b0c4de lightyellow ffffe0 limegreen 32cd32 linen faf0e6 mediumaquamarine 66cdaa mediumblue 0000cd \
    mediumorchid ba55d3 mediumpurple 9370db mediumseagreen 3cb371 mediumslateblue 7b68ee mediumspringgreen 00fa9a mediumturquoise 48d1cc mediumvioletred c71585 \
    midnightblue 191970 mintcream f5fffa mistyrose ffe4e1 moccasin ffe4b5 navajowhite ffdead oldlace fdf5e6 olivedrab 6b8e23 orangered ff4500 orchid da70d6 \
    palegoldenrod eee8aa palegreen 98fb98 paleturquoise afeeee palevioletred db7093 papayawhip ffefd5 peachpuff ffdab9 peru cd853f pink ffc0cb plum dda0dd \
    powderblue b0e0e6 rebeccapurple 663399 rosybrown bc8f8f royalblue 4169e1 saddlebrown 8b4513 salmon fa8072 sandybrown f4a460 seagreen 2e8b57 seashell fff5ee \
    sienna a0522d skyblue 87ceeb slateblue 6a5acd slategray 708090 slategrey 708090 snow fffafa springgreen 00ff7f steelblue 4682b4 tan d2b48c thistle d8bfd8 \
    tomato ff6347 turquoise 40e0d0 violet ee82ee wheat f5deb3 whitesmoke f5f5f5 yellowgreen 9acd32";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lengths_come_in_points_or_as_a_part_of_the_whole() {
        let letters = Letters { own: 10., page: 12. };
        let points = |text: &str| length(text, letters);
        for (text, expected) in [("12px", 9.), ("1.5em", 15.), ("2rem", 24.), (".5in", 36.), ("2.54cm", 72.), ("25.4mm", 72.), ("11pt", 11.), ("0", 0.), ("-4px", -3.), ("1pc", 12.), ("calc(1in + 4px)", 75.), ("calc(1in - 1em)", 62.)] {
            assert!(matches!(points(text), Some(Length::Points(found)) if (found - expected).abs() < 0.001), "{text}: {:?}", points(text));
        }
        assert_eq!(points("50%"), Some(Length::Part(0.5)));
        assert_eq!(points("calc(50% - 10px)"), Some(Length::Part(0.5)));
        for text in ["", "auto", "12", "px", "1.2.3px", "3fr", "calc(x)", "min(1px, 2px)"] {
            assert_eq!(points(text), None, "{text}");
        }
        assert_eq!((Length::Part(0.25).of(200.), Length::Points(3.).of(200.)), (50., 3.));
    }

    #[test]
    fn colours_come_by_their_numbers_names_and_places_on_the_wheel() {
        let own = Colour([1, 2, 3]);
        let hex = |text: &str| colour(text, own).map(|colour| colour.map_or("none".into(), Colour::hex));
        for (text, expected) in [
            ("#1f4e79", "1F4E79"),
            ("#fff", "FFFFFF"),
            ("#00000080", "7F7F7F"),
            ("rgb(255, 0, 10)", "FF000A"),
            ("rgb(100% 0% 0% / 50%)", "FF8080"),
            ("rgba(0,0,0,.5)", "808080"),
            ("rgba(0,0,0,0)", "none"),
            ("hsl(120, 100%, 25%)", "008000"),
            ("hsl(0deg 0% 50%)", "808080"),
            ("RebeccaPurple", "663399"),
            ("transparent", "none"),
            ("currentColor", "010203"),
        ] {
            assert_eq!(hex(text).as_deref(), Some(expected), "{text}");
        }
        for text in ["", "#12", "#ggg", "rgb(1,2)", "solid", "url(a.png)", "none"] {
            assert_eq!(hex(text), None, "{text}");
        }
        assert_eq!(any_colour("1px solid rgba(0, 0, 0, 1)", own), Some(Some(Colour::BLACK)));
        assert_eq!(any_colour("linear-gradient(90deg, #112233 0%, white)", own).flatten().map(Colour::hex).as_deref(), Some("112233"));
        assert_eq!(any_colour("url(a.png) no-repeat", own), None);
        assert_eq!(NAMED.split_ascii_whitespace().count() % 2, 0);
    }
}
