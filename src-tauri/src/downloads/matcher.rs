//! Compares a game's name with the name a source gives a download. A download matches when
//! it is the game's name alone or followed only by version, edition and packaging words,
//! so "Hades" does not bring "Hades II". When in doubt it does not match: the user can
//! still find the download by searching the sources.

/// Stands for "what follows is not part of the name": a tag, a dotted version, a plus sign.
const CUT: &str = "\u{1}";

/// Words that may follow a game's name in a download without making it another game.
const EXTRA_WORDS: &[&str] = &[
    "edition", "deluxe", "digital", "ultimate", "definitive", "complete", "gold", "goty", "premium", "standard", "supporter",
    "collectors", "anniversary", "enhanced", "directors", "cut", "bundle", "early", "access", "update", "build", "version",
    "ver", "release", "hotfix", "patch", "dlc", "dlcs", "bonus", "ost", "multi", "free", "download",
    "portable", "repack", "windows", "win", "win32", "win64", "pc", "x64", "x86", "gog", "steam", "incl", "includes", "including", "all",
    "with", "the", "game", "of", "year", "final", "full", "eng", "english", "ptbr", "portuguese", "portugues",
];

/// Extra words that take a number.
const NUMBERED: &[&str] = &["build", "version", "ver", "update", "patch", "hotfix"];

fn fold(c: char) -> &'static str {
    match c {
        'á' | 'à' | 'â' | 'ã' | 'ä' | 'å' | 'ā' => "a",
        'é' | 'è' | 'ê' | 'ë' | 'ē' => "e",
        'í' | 'ì' | 'î' | 'ï' | 'ī' => "i",
        'ó' | 'ò' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' => "o",
        'ú' | 'ù' | 'û' | 'ü' | 'ū' => "u",
        'ç' => "c",
        'ñ' => "n",
        'ß' => "ss",
        'æ' => "ae",
        'œ' => "oe",
        _ => "",
    }
}

/// Roman numerals games use, as digits. Not "I" (a word) nor "X" (Mega Man X is not 10).
fn numeral(word: &str) -> Option<&'static str> {
    Some(match word {
        "ii" => "2",
        "iii" => "3",
        "iv" => "4",
        "v" => "5",
        "vi" => "6",
        "vii" => "7",
        "viii" => "8",
        "ix" => "9",
        "xi" => "11",
        "xii" => "12",
        "xiii" => "13",
        "xiv" => "14",
        "xv" => "15",
        "xvi" => "16",
        _ => return None,
    })
}

fn is_dotted_version(raw: &str) -> bool {
    let t = raw.trim_start_matches(['v', 'V']);
    t.contains('.')
        && t.starts_with(|c: char| c.is_ascii_digit())
        && t.split('.').all(|p| p.starts_with(|c: char| c.is_ascii_digit()) && p.chars().all(|c| c.is_ascii_alphanumeric()))
}

fn push_words(raw: &str, out: &mut Vec<String>) {
    let raw = raw.trim_matches(|c: char| !c.is_alphanumeric() && c != '&' && c != '+');
    if is_dotted_version(raw) {
        out.push(CUT.into());
        return;
    }
    let mut word = String::new();
    let mut flush = |word: &mut String| {
        if !word.is_empty() {
            out.push(numeral(word).map(str::to_string).unwrap_or_else(|| word.clone()));
            word.clear();
        }
    };
    for c in raw.chars().flat_map(char::to_lowercase) {
        match c {
            // "Don't" is "dont"; trademark signs are not letters of the name.
            '\'' | '’' | '`' | '™' | '®' | '©' => {}
            '&' => {
                flush(&mut word);
                word.push_str("and");
                flush(&mut word);
            }
            '+' => {
                flush(&mut word);
                word.push_str(CUT);
                flush(&mut word);
            }
            c if c.is_alphanumeric() => {
                let plain = fold(c);
                if plain.is_empty() { word.push(c) } else { word.push_str(plain) }
            }
            _ => flush(&mut word),
        }
    }
    flush(&mut word);
}

/// The words of a title; `[tags]` and `(tags)` after its start become one [`CUT`].
fn words(title: &str) -> Vec<String> {
    let mut plain = String::with_capacity(title.len());
    let mut depth = 0usize;
    for c in title.chars() {
        match c {
            '(' | '[' | '{' => {
                depth += 1;
                if depth == 1 {
                    plain.push_str(" ( ");
                }
            }
            ')' | ']' | '}' => depth = depth.saturating_sub(1),
            _ if depth > 0 => {}
            _ => plain.push(c),
        }
    }
    let mut out = Vec::new();
    for raw in plain.split_whitespace() {
        if raw == "(" {
            // A tag before the name ("[DL] Game") says nothing.
            if !out.is_empty() {
                out.push(CUT.into());
            }
        } else {
            push_words(raw, &mut out);
        }
    }
    out
}

fn is_extra(word: &str) -> bool {
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    word == CUT || EXTRA_WORDS.contains(&word) || word.strip_prefix('v').is_some_and(digits) || word.strip_prefix('b').is_some_and(digits)
}

/// A game of the library, ready to look for.
pub struct GameKey {
    words: Vec<String>,
    pub steam_id: Option<String>,
    platform: Option<String>,
}

impl GameKey {
    fn new(title: &str, steam_id: Option<&str>, platform: Option<&str>) -> Self {
        let mut words = words(title);
        words.retain(|w| w != CUT);
        Self { words, steam_id: steam_id.map(str::to_string), platform: platform.map(str::to_lowercase) }
    }

    pub fn pc(title: &str, steam_id: Option<&str>) -> Self {
        Self::new(title, steam_id, None)
    }

    pub fn console(title: &str, platform: &str) -> Self {
        Self::new(title, None, Some(platform))
    }

    pub fn first_word(&self) -> Option<&str> {
        self.words.first().map(String::as_str)
    }

    pub fn same_platform(&self, other: Option<&str>) -> bool {
        fn alias(p: &str) -> &str {
            match p {
                "gamecube" | "ngc" => "gc",
                "psx" | "playstation" => "ps1",
                "genesis" => "megadrive",
                p => p,
            }
        }
        match (self.platform.as_deref(), other) {
            (None, None) => true,
            (Some(a), Some(b)) => alias(a) == alias(b),
            _ => false,
        }
    }
}

/// A download's name. "Name A / Name B" is the same game under two names.
pub struct ReleaseKey {
    names: Vec<Vec<String>>,
}

impl ReleaseKey {
    pub fn new(title: &str) -> Self {
        let mut names: Vec<Vec<String>> = Vec::new();
        for part in title.split(" / ").flat_map(|t| t.split(" | ")) {
            let w = words(part);
            if w.iter().any(|w| w != CUT) {
                names.push(w);
            }
        }
        Self { names }
    }

    pub fn first_words(&self) -> impl Iterator<Item = &str> {
        let mut seen: Vec<&str> = Vec::new();
        for name in &self.names {
            if let Some(first) = name.iter().find(|w| *w != CUT) {
                if !seen.contains(&first.as_str()) {
                    seen.push(first);
                }
            }
        }
        seen.into_iter()
    }

    /// 2 for the same name, 1 for the name plus packaging words, `None` for another game.
    pub fn score(&self, game: &GameKey) -> Option<u8> {
        if game.words.is_empty() {
            return None;
        }
        self.names
            .iter()
            .filter_map(|name| {
                let start = name.iter().position(|w| w != CUT)?;
                let rest = name[start..].strip_prefix(game.words.as_slice())?;
                match rest.first() {
                    None => Some(2),
                    // Up to the first cut every word must be a known extra; after it, anything goes.
                    Some(_) => {
                        let mut previous = "";
                        rest.iter()
                            .take_while(|w| *w != CUT && !is_version(w))
                            .all(|w| {
                                // "Build 1234", but not "Portal 2".
                                let numbered = NUMBERED.contains(&previous) && w.bytes().all(|b| b.is_ascii_digit());
                                previous = w;
                                numbered || is_extra(w)
                            })
                            .then_some(1)
                    }
                }
            })
            .max()
    }

    pub fn search_score(&self, query: &Query) -> Option<u8> {
        let (last, whole) = query.words.split_last()?;
        self.names
            .iter()
            .filter(|name| whole.iter().all(|q| name.contains(q)) && name.iter().any(|w| w.starts_with(last.as_str())))
            .map(|name| if name.first() == query.words.first() { 2 } else { 1 })
            .max()
    }
}

fn is_version(word: &str) -> bool {
    word.strip_prefix('v').is_some_and(|d| !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit()))
}

pub struct Query {
    words: Vec<String>,
}

impl Query {
    pub fn new(text: &str) -> Self {
        let mut words = words(text);
        words.retain(|w| w != CUT);
        Self { words }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn score(game: &str, release: &str) -> Option<u8> {
        ReleaseKey::new(release).score(&GameKey::pc(game, None))
    }

    #[test]
    fn the_same_game_under_other_packaging() {
        for (game, release) in [
            ("Hades", "Hades v1.38290"),
            ("Hades", "Hades: Deluxe Edition (v1.0 + OST)"),
            ("Portal", "Portal [Free Download]"),
            ("Baldur's Gate 3", "Baldurs Gate III – v4.1.1 + 2 DLCs"),
            ("Pokémon Fã", "Pokemon Fa Build 1234"),
            ("Final Fantasy VII", "FINAL FANTASY 7 GOTY"),
            ("Ori & the Forest", "Ori and the Forest: Definitive Edition"),
            ("Nave Livre", "[DL] Nave Livre v2 qualquer coisa depois"),
            ("Nome Novo", "Nome Antigo / Nome Novo v1.1"),
        ] {
            assert!(score(game, release).is_some(), "{game} x {release}");
        }
        assert_eq!(score("Hades", "HADES™"), Some(2));
    }

    #[test]
    fn another_game_with_the_same_start_does_not_match() {
        for (game, release) in [
            ("Hades", "Hades II v0.9"),
            ("Portal", "Portal 2"),
            ("Portal", "Portal Knights v1.2"),
            ("Resident Evil 4", "Resident Evil 4 Remake"),
            ("Mega Man 10", "Mega Man X"),
            ("The Forest", "Sons of the Forest"),
            ("Half", "Half-Life"),
            ("", "Qualquer"),
            ("™", "Qualquer"),
        ] {
            assert_eq!(score(game, release), None, "{game} x {release}");
        }
    }
}
