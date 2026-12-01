//! The only colours and sizes a widget can name.
//!
//! A spec never carries a hex value or a pixel length. It names a semantic
//! token, and the token maps to a `camp_theme` value here. That is how an
//! agent-built widget matches the app by construction: there is nothing else
//! it can express.

use camp_theme::{Len, Rgba, color};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// A semantic colour.
///
/// `correct` and `wrong` mean right and wrong answers and nothing else; use a
/// `series*` token to tell lines apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ColorToken {
    /// The course's accent colour.
    #[default]
    Accent,
    AccentSoft,
    Ink,
    InkSoft,
    InkFaint,
    Correct,
    CorrectSoft,
    Wrong,
    WrongSoft,
    Gold,
    Olive,
    Cream,
    Paper,
    Series1,
    Series2,
    Series3,
    Series4,
    Series5,
}

impl ColorToken {
    /// Series tokens in order, for renderers that colour layers by position.
    pub const SERIES: [ColorToken; 5] = [
        Self::Series1,
        Self::Series2,
        Self::Series3,
        Self::Series4,
        Self::Series5,
    ];

    /// The palette value. `accent` is the course colour when one is given.
    pub fn rgba(self, course_accent: Option<Rgba>) -> Rgba {
        let accent = course_accent.unwrap_or(color::ACCENT);
        match self {
            Self::Accent => accent,
            Self::AccentSoft => match course_accent {
                Some(a) => a.mix(color::PAPER, 0.18),
                None => color::ACCENT_SOFT,
            },
            Self::Ink => color::INK,
            Self::InkSoft => color::INK_SOFT,
            Self::InkFaint => color::INK_FAINT,
            Self::Correct => color::CORRECT,
            Self::CorrectSoft => color::CORRECT_SOFT,
            Self::Wrong => color::WRONG,
            Self::WrongSoft => color::WRONG_SOFT,
            Self::Gold => color::GOLD,
            Self::Olive => color::OLIVE,
            Self::Cream => color::CREAM,
            Self::Paper => color::PAPER,
            // Series stay on the palette's hues: accent first, then olive,
            // ink, a deepened sun (raw sun is too light on paper), faint ink.
            Self::Series1 => accent,
            Self::Series2 => color::OLIVE,
            Self::Series3 => color::INK,
            Self::Series4 => color::SUN.mix(color::INK, 0.7),
            Self::Series5 => color::INK_FAINT,
        }
    }
}

/// The emphasis of a card, badge, readout or button.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Tone {
    #[default]
    Neutral,
    Accent,
    Correct,
    Wrong,
    Gold,
}

impl Tone {
    /// Foreground and soft background for this tone.
    pub fn colors(self) -> (ColorToken, ColorToken) {
        match self {
            Self::Neutral => (ColorToken::Ink, ColorToken::Cream),
            Self::Accent => (ColorToken::Accent, ColorToken::AccentSoft),
            Self::Correct => (ColorToken::Ink, ColorToken::CorrectSoft),
            Self::Wrong => (ColorToken::Wrong, ColorToken::WrongSoft),
            Self::Gold => (ColorToken::Ink, ColorToken::Gold),
        }
    }
}

/// The spacing scale for gaps and padding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Space {
    None,
    Xs,
    Sm,
    #[default]
    Md,
    Lg,
    Xl,
}

impl Space {
    pub fn len(self) -> Len {
        Len(match self {
            Self::None => 0.0,
            Self::Xs => 4.0,
            Self::Sm => 8.0,
            Self::Md => 12.0,
            Self::Lg => 18.0,
            Self::Xl => 28.0,
        })
    }
}

/// The height of a plot, canvas or diagram.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Height {
    Sm,
    #[default]
    Md,
    Lg,
}

impl Height {
    pub fn len(self) -> Len {
        Len(match self {
            Self::Sm => 140.0,
            Self::Md => 220.0,
            Self::Lg => 320.0,
        })
    }
}

/// Text size, for labels drawn inside plots and canvases.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TextSize {
    Sm,
    #[default]
    Md,
    Lg,
}

impl TextSize {
    pub fn len(self) -> Len {
        Len(match self {
            Self::Sm => 11.0,
            Self::Md => 13.0,
            Self::Lg => 16.0,
        })
    }
}

/// Line weight for strokes in plots and canvases.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Stroke {
    Thin,
    #[default]
    Regular,
    Bold,
}

impl Stroke {
    pub fn len(self) -> Len {
        Len(match self {
            Self::Thin => 1.0,
            Self::Regular => 2.0,
            Self::Bold => 3.5,
        })
    }
}

/// Cross-axis alignment in a stack or row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Align {
    #[default]
    Start,
    Center,
    End,
    Stretch,
}

/// The fixed set of sound effects a widget may play.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SoundCue {
    Correct,
    Wrong,
    Tick,
    Pop,
    Whoosh,
    Chime,
    Thud,
}

impl SoundCue {
    pub const ALL: [SoundCue; 7] = [
        Self::Correct,
        Self::Wrong,
        Self::Tick,
        Self::Pop,
        Self::Whoosh,
        Self::Chime,
        Self::Thud,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Correct => "correct",
            Self::Wrong => "wrong",
            Self::Tick => "tick",
            Self::Pop => "pop",
            Self::Whoosh => "whoosh",
            Self::Chime => "chime",
            Self::Thud => "thud",
        }
    }

    pub fn from_name(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.name() == s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accent_follows_course() {
        let course = Rgba::from_hex("#769826").unwrap();
        assert_eq!(ColorToken::Accent.rgba(None), color::ACCENT);
        assert_eq!(ColorToken::Accent.rgba(Some(course)), course);
        assert_eq!(ColorToken::Series1.rgba(Some(course)), course);
    }

    #[test]
    fn sound_names_round_trip() {
        for c in SoundCue::ALL {
            assert_eq!(SoundCue::from_name(c.name()), Some(c));
            assert_eq!(serde_json::to_value(c).unwrap(), c.name());
        }
    }
}
