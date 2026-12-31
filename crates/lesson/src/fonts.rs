//! The fonts a page may use: ours, from inside the app (`fonts/`, each
//! file as its makers publish it: THIRD_PARTY.md). Pages were written for
//! Google Fonts, and name fonts from there: each name gets our font, or
//! the one of ours that's most like it. A name that isn't here falls to
//! the page's next choice, one of the Mac's.

use crate::rules::ADDRESS;

/// Where they are, under the page's address.
const FOLDER: &str = "fonts/";

/// One of ours: its name, its files (name, italic, bytes), its weights,
/// and the names it stands in for.
struct Font {
    name: &'static str,
    files: &'static [(&'static str, bool, &'static [u8])],
    weights: &'static str,
    /// Spelled as Google Fonts has them.
    for_: &'static [&'static str],
}

macro_rules! file {
    ($name:literal, $italic:literal) => {
        ($name, $italic, include_bytes!(concat!("../fonts/", $name)))
    };
}

static OURS: [Font; 6] = [
    Font {
        name: "Inter",
        files: &[file!("Inter.ttf", false)],
        weights: "100 900",
        for_: &[
            "Inter Tight", "Roboto", "Roboto Flex", "Open Sans", "Lato", "Montserrat", "Poppins", "DM Sans", "Work Sans", "Source Sans 3", "Source Sans Pro", "Noto Sans", "IBM Plex Sans", "Manrope", "Plus Jakarta Sans", "Outfit",
            "Space Grotesk", "Sora", "Figtree", "Public Sans", "Raleway", "Karla", "Instrument Sans", "Bricolage Grotesque", "Archivo", "Geist", "Schibsted Grotesk", "Hanken Grotesk", "Albert Sans", "Lexend", "Urbanist", "Onest", "Syne", "Barlow",
        ],
    },
    Font {
        name: "Lora",
        files: &[file!("Lora.ttf", false), file!("Lora-Italic.ttf", true)],
        weights: "400 700",
        for_: &[
            "Merriweather", "Source Serif 4", "Source Serif Pro", "Crimson Pro", "Crimson Text", "EB Garamond", "Libre Baskerville", "Newsreader", "Literata", "Noto Serif", "IBM Plex Serif", "Spectral", "Cormorant Garamond", "Bitter",
            "Roboto Slab", "Gelasio", "Alegreya", "Vollkorn",
        ],
    },
    Font {
        name: "Playfair Display",
        files: &[file!("PlayfairDisplay.ttf", false), file!("PlayfairDisplay-Italic.ttf", true)],
        weights: "400 900",
        for_: &["Playfair", "Fraunces", "DM Serif Display", "DM Serif Text", "Instrument Serif", "Abril Fatface", "Bodoni Moda", "Young Serif", "Gloock"],
    },
    Font {
        name: "Nunito",
        files: &[file!("Nunito.ttf", false)],
        weights: "200 1000",
        for_: &["Nunito Sans", "Quicksand", "Fredoka", "Fredoka One", "Baloo 2", "Comfortaa", "Varela Round", "Rubik", "M PLUS Rounded 1c", "Comic Neue"],
    },
    Font {
        name: "Caveat",
        files: &[file!("Caveat.ttf", false)],
        weights: "400 700",
        for_: &["Caveat Brush", "Patrick Hand", "Kalam", "Indie Flower", "Shadows Into Light", "Gloria Hallelujah", "Architects Daughter", "Handlee", "Gochi Hand", "Permanent Marker", "Dancing Script", "Pacifico", "Reenie Beanie", "Nanum Pen Script"],
    },
    Font {
        name: "JetBrains Mono",
        files: &[file!("JetBrainsMono.ttf", false)],
        weights: "100 800",
        for_: &["Fira Code", "Fira Mono", "Source Code Pro", "IBM Plex Mono", "Space Mono", "DM Mono", "Roboto Mono", "Geist Mono", "Inconsolata", "Courier Prime", "Ubuntu Mono", "Noto Sans Mono", "Martian Mono"],
    },
];

/// The font at `address`, whole.
pub(crate) fn at(address: &str) -> Option<&'static [u8]> {
    let name = address.strip_prefix(ADDRESS)?.strip_prefix(FOLDER)?;
    OURS.iter().flat_map(|f| f.files).find(|(n, ..)| *n == name).map(|(.., bytes)| *bytes)
}

/// Gives the page `html` the fonts, but for the names it has fonts of its
/// own for. Not as a style sheet: a page may count or change its sheets. A
/// file is read only once a text uses it.
pub(crate) fn script(html: &str) -> String {
    let lower = html.to_lowercase();
    let its_own: Vec<&str> = lower
        .split("@font-face")
        .skip(1)
        .filter_map(|r| r.split('}').next()?.split_once("font-family")?.1.trim_start().strip_prefix(':')?.split(';').next())
        .map(|n| n.trim().trim_matches(['"', '\'']))
        .collect();
    let mut faces = Vec::new();
    for f in &OURS {
        for name in std::iter::once(&f.name).chain(f.for_).filter(|n| !its_own.contains(&&*n.to_lowercase())) {
            for (file, italic, _) in f.files {
                faces.push([name.to_string(), format!("url(\"{ADDRESS}{FOLDER}{file}\")"), f.weights.into(), if *italic { "italic" } else { "normal" }.into()]);
            }
        }
    }
    // As data (JSON), like everything that goes into a script here.
    format!("for (const [name, src, weight, style] of {}) document.fonts.add(new FontFace(name, src, {{ weight, style, display: 'block' }}));", serde_json::json!(faces))
}

/// Their names, for the assistant.
pub fn names() -> [&'static str; 6] {
    OURS.each_ref().map(|f| f.name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_name_has_one_font_and_only_ours_are_served() {
        let mut names: Vec<_> = OURS.iter().flat_map(|f| std::iter::once(f.name).chain(f.for_.iter().copied())).collect();
        let all = names.len();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), all, "a name twice");
        assert!(names.iter().all(|n| n.chars().all(|c| c.is_ascii_alphanumeric() || c == ' ')));
        let mut size = 0;
        for (file, _, bytes) in OURS.iter().flat_map(|f| f.files) {
            assert_eq!(&bytes[..4], [0, 1, 0, 0], "{file} is a TrueType font");
            assert_eq!(at(&format!("{ADDRESS}fonts/{file}")), Some(*bytes));
            size += bytes.len();
        }
        assert!(size < 3_000_000, "{size}");
        for no in ["fonts/", "fonts/x.ttf", "fonts/../saved", "Inter.ttf", ""] {
            assert_eq!(at(&format!("{ADDRESS}{no}")), None, "{no}");
        }
        assert_eq!(at("https://page/fonts/Inter.ttf"), None);
    }

    #[test]
    fn a_page_keeps_the_fonts_it_carries() {
        let all = script("<p>Inter and Lora</p>");
        assert!(all.contains("\"Inter\"") && all.contains("\"Lora\"") && all.contains("\"Merriweather\""));
        let own = script("<style>@FONT-FACE { font-family: 'inter'; src: url(data:font/woff2;base64,AA) } @font-face{src:url(/lora/a);font-family:Roboto Flex;} p { font-family: Lora }</style>");
        assert!(!own.contains("\"Inter\"") && own.contains("\"Lora\"") && own.contains("\"Roboto\"") && !own.contains("\"Roboto Flex\""));
    }

    /// The accents of Europe's languages in Latin letters.
    #[test]
    fn they_have_the_accents() {
        for (file, _, bytes) in OURS.iter().flat_map(|f| f.files) {
            let face = ttf_parser::Face::parse(bytes, 0).unwrap();
            let missing: String = "ÀÁÂÃÄÅÆÇÈÉÊËÌÍÎÏÐÑÒÓÔÕÖØÙÚÛÜÝÞßàáâãäåæçèéêëìíîïðñòóôõöøùúûüýþÿĀāĂăĄąĆćĊċČčĎďĐđĒēĖėĘęĚěĞğĠġĢģĦħĪīĮįİıĶķĹĺĻļĽľŁłŃńŅņŇňŐőŒœŔŕŘřŚśŞşŠšŢţŤťŪūŮůŰűŲųŴŵŶŷŸŹźŻżŽžȘșȚț€„“”‚‘’«»–—…"
                .chars()
                .filter(|c| face.glyph_index(*c).is_none())
                .collect();
            assert_eq!(missing, "", "{file}");
        }
    }
}
