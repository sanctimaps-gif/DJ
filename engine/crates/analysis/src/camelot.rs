//! Musical keys, Camelot wheel and Open Key notation, harmonic compatibility.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Mode {
    Major,
    Minor,
}

/// `tonic` is a pitch class (0 = C … 11 = B).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Key {
    pub tonic: u8,
    pub mode: Mode,
}

const NAMES: [&str; 12] = ["C", "Db", "D", "Eb", "E", "F", "F#", "G", "Ab", "A", "Bb", "B"];
const NAMES_MINOR: [&str; 12] = ["C", "C#", "D", "Eb", "E", "F", "F#", "G", "G#", "A", "Bb", "B"];

impl Key {
    pub fn new(tonic: u8, mode: Mode) -> Self {
        Self { tonic: tonic % 12, mode }
    }

    pub fn name(&self) -> String {
        match self.mode {
            Mode::Major => format!("{} major", NAMES[self.tonic as usize]),
            Mode::Minor => format!("{} minor", NAMES_MINOR[self.tonic as usize]),
        }
    }

    /// Short name: "Am", "F#", "Ebm"…
    pub fn short(&self) -> String {
        match self.mode {
            Mode::Major => NAMES[self.tonic as usize].to_string(),
            Mode::Minor => format!("{}m", NAMES_MINOR[self.tonic as usize]),
        }
    }

    /// Camelot number 1..=12.
    pub fn camelot_number(&self) -> u8 {
        // Major: C = 8B; each fifth up = +1. Minor: A = 8A.
        let base = match self.mode {
            Mode::Major => self.tonic,
            Mode::Minor => (self.tonic + 3) % 12, // relative major
        };
        // position on circle of fifths from C
        let fifths = (base as u32 * 7) % 12;
        (((fifths + 7) % 12) + 1) as u8
    }

    pub fn camelot(&self) -> String {
        format!("{}{}", self.camelot_number(), if self.mode == Mode::Major { 'B' } else { 'A' })
    }

    /// Open Key notation (1d = C major, 1m = A minor).
    pub fn open_key(&self) -> String {
        let n = ((self.camelot_number() as i32 - 8).rem_euclid(12) + 1) as u8;
        format!("{}{}", n, if self.mode == Mode::Major { 'd' } else { 'm' })
    }

    pub fn from_camelot(s: &str) -> Option<Key> {
        let s = s.trim().to_ascii_uppercase();
        let (num, letter) = s.split_at(s.len().checked_sub(1)?);
        let n: u8 = num.parse().ok()?;
        if !(1..=12).contains(&n) {
            return None;
        }
        let mode = match letter {
            "A" => Mode::Minor,
            "B" => Mode::Major,
            _ => return None,
        };
        (0..12u8).map(|t| Key::new(t, mode)).find(|k| k.camelot_number() == n)
    }

    /// Parses "Am", "A minor", "F#m", "Gb", "C major", "8A", "1d"/"1m"…
    pub fn parse(s: &str) -> Option<Key> {
        let t = s.trim();
        if t.is_empty() {
            return None;
        }
        if let Some(k) = Key::from_camelot(t) {
            return Some(k);
        }
        let lower = t.to_ascii_lowercase();
        if let Some(stripped) = lower.strip_suffix('d').or_else(|| lower.strip_suffix('m')) {
            if let Ok(n) = stripped.parse::<u8>() {
                if (1..=12).contains(&n) {
                    let cam = ((n as i32 - 1 + 7).rem_euclid(12) + 1) as u8;
                    let letter = if lower.ends_with('d') { "B" } else { "A" };
                    return Key::from_camelot(&format!("{cam}{letter}"));
                }
            }
        }
        let mut chars = t.chars();
        let letter = chars.next()?.to_ascii_uppercase();
        let mut tonic: i32 = match letter {
            'C' => 0,
            'D' => 2,
            'E' => 4,
            'F' => 5,
            'G' => 7,
            'A' => 9,
            'B' => 11,
            _ => return None,
        };
        let rest: String = chars.collect();
        let mut rest = rest.trim().to_string();
        if rest.starts_with('#') || rest.starts_with('♯') {
            tonic += 1;
            rest = rest.chars().skip(1).collect();
        } else if rest.starts_with('b') || rest.starts_with('♭') {
            tonic -= 1;
            rest = rest.chars().skip(1).collect();
        }
        let r = rest.trim().to_ascii_lowercase();
        let mode = if r == "m" || r.starts_with("min") || r == "-" {
            Mode::Minor
        } else if r.is_empty() || r.starts_with("maj") || r == "M".to_ascii_lowercase() {
            Mode::Major
        } else {
            return None;
        };
        Some(Key::new(tonic.rem_euclid(12) as u8, mode))
    }
}

/// Harmonic relation between two Camelot codes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum Compatibility {
    Perfect,
    /// ±1 on the wheel, same letter.
    Adjacent,
    /// Same number, other letter (relative major/minor).
    Relative,
    /// +2 ("energy boost") or +7 semitone moves: usable but riskier.
    Energy,
    None,
}

pub fn camelot_compatible(a: &str, b: &str) -> Compatibility {
    let (Some(ka), Some(kb)) = (Key::from_camelot(a), Key::from_camelot(b)) else {
        return Compatibility::None;
    };
    let na = ka.camelot_number() as i32;
    let nb = kb.camelot_number() as i32;
    let d = (nb - na).rem_euclid(12);
    if ka.mode == kb.mode {
        match d {
            0 => Compatibility::Perfect,
            1 | 11 => Compatibility::Adjacent,
            2 | 7 => Compatibility::Energy,
            _ => Compatibility::None,
        }
    } else if d == 0 {
        Compatibility::Relative
    } else {
        Compatibility::None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn camelot_table() {
        let cases = [
            (0, Mode::Major, "8B"),
            (7, Mode::Major, "9B"),
            (5, Mode::Major, "7B"),
            (11, Mode::Major, "1B"),
            (9, Mode::Minor, "8A"),
            (4, Mode::Minor, "9A"),
            (2, Mode::Minor, "7A"),
            (8, Mode::Minor, "1A"),
            (0, Mode::Minor, "5A"),
            (1, Mode::Major, "3B"),
        ];
        for (t, m, c) in cases {
            assert_eq!(Key::new(t, m).camelot(), c, "{}", Key::new(t, m).name());
            assert_eq!(Key::from_camelot(c), Some(Key::new(t, m)));
        }
    }

    #[test]
    fn open_key() {
        assert_eq!(Key::new(0, Mode::Major).open_key(), "1d");
        assert_eq!(Key::new(9, Mode::Minor).open_key(), "1m");
        assert_eq!(Key::new(7, Mode::Major).open_key(), "2d");
    }

    #[test]
    fn parse_names() {
        assert_eq!(Key::parse("Am"), Some(Key::new(9, Mode::Minor)));
        assert_eq!(Key::parse("A minor"), Some(Key::new(9, Mode::Minor)));
        assert_eq!(Key::parse("F#m"), Some(Key::new(6, Mode::Minor)));
        assert_eq!(Key::parse("Gb"), Some(Key::new(6, Mode::Major)));
        assert_eq!(Key::parse("8A"), Some(Key::new(9, Mode::Minor)));
        assert_eq!(Key::parse("1d"), Some(Key::new(0, Mode::Major)));
        assert_eq!(Key::parse("1m"), Some(Key::new(9, Mode::Minor)));
        assert_eq!(Key::parse("Cmaj"), Some(Key::new(0, Mode::Major)));
        assert_eq!(Key::parse("xyz"), None);
    }

    #[test]
    fn harmonic_rules() {
        assert_eq!(camelot_compatible("8A", "8A"), Compatibility::Perfect);
        assert_eq!(camelot_compatible("8A", "9A"), Compatibility::Adjacent);
        assert_eq!(camelot_compatible("8A", "7A"), Compatibility::Adjacent);
        assert_eq!(camelot_compatible("12A", "1A"), Compatibility::Adjacent);
        assert_eq!(camelot_compatible("8A", "8B"), Compatibility::Relative);
        assert_eq!(camelot_compatible("8A", "10A"), Compatibility::Energy);
        assert_eq!(camelot_compatible("8A", "3B"), Compatibility::None);
    }
}
