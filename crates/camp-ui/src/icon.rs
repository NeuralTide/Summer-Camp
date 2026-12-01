//! Icons, ported from `packages/ui/src/components/Icons.tsx`.
//!
//! Each icon is an SVG file in `assets/icons`, ported from the TSX paths. GPUI's
//! `svg()` renders an SVG as a coverage mask filled with the current text
//! colour, which is exactly `stroke="currentColor"`: set the colour with
//! `.text_color(..)` on the icon or any ancestor.
//!
//! Sizes are CSS pixels, as the TSX passes them (`<IconHome size={19} />`).

use gpui::{ImageSource, Img, SharedString, img, prelude::*, svg};

use crate::style::css;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Icon {
    Home,
    Sparkle,
    Path,
    Plus,
    Gear,
    Flame,
    Bolt,
    Star,
    Heart,
    Lock,
    Check,
    Cross,
    ChevronUp,
    ChevronDown,
    ChevronRight,
    Book,
    Dumbbell,
    Trash,
    User,
    Kebab,
    Trophy,
    Info,
    Transfer,
    Clock,
    /// The exercise hint's light bulb (inline in ExercisePlayer.tsx).
    Bulb,
}

impl Icon {
    pub const ALL: [Icon; 25] = [
        Icon::Home,
        Icon::Sparkle,
        Icon::Path,
        Icon::Plus,
        Icon::Gear,
        Icon::Flame,
        Icon::Bolt,
        Icon::Star,
        Icon::Heart,
        Icon::Lock,
        Icon::Check,
        Icon::Cross,
        Icon::ChevronUp,
        Icon::ChevronDown,
        Icon::ChevronRight,
        Icon::Book,
        Icon::Dumbbell,
        Icon::Trash,
        Icon::User,
        Icon::Kebab,
        Icon::Trophy,
        Icon::Info,
        Icon::Transfer,
        Icon::Clock,
        Icon::Bulb,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Icon::Home => "home",
            Icon::Sparkle => "sparkle",
            Icon::Path => "path",
            Icon::Plus => "plus",
            Icon::Gear => "gear",
            Icon::Flame => "flame",
            Icon::Bolt => "bolt",
            Icon::Star => "star",
            Icon::Heart => "heart",
            Icon::Lock => "lock",
            Icon::Check => "check",
            Icon::Cross => "cross",
            Icon::ChevronUp => "chevron-up",
            Icon::ChevronDown => "chevron-down",
            Icon::ChevronRight => "chevron-right",
            Icon::Book => "book",
            Icon::Dumbbell => "dumbbell",
            Icon::Trash => "trash",
            Icon::User => "user",
            Icon::Kebab => "kebab",
            Icon::Trophy => "trophy",
            Icon::Info => "info",
            Icon::Transfer => "transfer",
            Icon::Clock => "clock",
            Icon::Bulb => "bulb",
        }
    }

    pub fn path(self) -> SharedString {
        format!("icons/{}.svg", self.name()).into()
    }

    /// The `size` default in Icons.tsx, used when a call site passes none.
    pub fn default_size(self) -> f32 {
        match self {
            Icon::Home | Icon::Sparkle | Icon::Lock | Icon::User => 20.0,
            Icon::Path | Icon::Plus | Icon::Gear | Icon::Check | Icon::Cross | Icon::Book => 22.0,
            Icon::Flame | Icon::Bolt | Icon::Star | Icon::Heart => 17.0,
            Icon::ChevronUp
            | Icon::ChevronDown
            | Icon::ChevronRight
            | Icon::Trash
            | Icon::Clock => 16.0,
            Icon::Bulb => 14.0,
            Icon::Dumbbell | Icon::Kebab | Icon::Trophy | Icon::Info | Icon::Transfer => 18.0,
        }
    }
}

/// An icon at `size` CSS pixels, tinted by the inherited text colour.
///
/// GPUI paints an SVG in the colour set on the `Svg` element itself and does
/// not inherit text colour the way CSS `currentColor` does, so an icon built
/// bare paints nothing. This reads the inherited colour when it renders.
pub fn icon(which: Icon, size: f32) -> IconView {
    IconView { which, size }
}

/// An icon at its Icons.tsx default size.
pub fn icon_default(which: Icon) -> IconView {
    icon(which, which.default_size())
}

/// See [`icon`].
#[derive(IntoElement)]
pub struct IconView {
    which: Icon,
    size: f32,
}

impl RenderOnce for IconView {
    fn render(self, window: &mut gpui::Window, _cx: &mut gpui::App) -> impl IntoElement {
        let color = window.text_style().color;
        svg()
            .path(self.which.path())
            .size(css(self.size))
            .flex_none()
            .text_color(color)
    }
}

/// The product mark (campfire), in its own colours: ink, flame and accent.
pub fn mark(size: f32) -> Img {
    img(ImageSource::Resource(gpui::Resource::Embedded(
        "icons/mark.svg".into(),
    )))
    .size(css(size))
    .flex_none()
}

/// The course-map scenery art, `packages/ui/src/assets/scenery`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Scenery {
    Boulder,
    Campfire,
    Canoe,
    Grass,
    Pine,
    RockA,
    RockB,
    Tent,
}

impl Scenery {
    pub const ALL: [Scenery; 8] = [
        Scenery::Boulder,
        Scenery::Campfire,
        Scenery::Canoe,
        Scenery::Grass,
        Scenery::Pine,
        Scenery::RockA,
        Scenery::RockB,
        Scenery::Tent,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Scenery::Boulder => "boulder",
            Scenery::Campfire => "campfire",
            Scenery::Canoe => "canoe",
            Scenery::Grass => "grass",
            Scenery::Pine => "pine",
            Scenery::RockA => "rock-a",
            Scenery::RockB => "rock-b",
            Scenery::Tent => "tent",
        }
    }

    /// Intrinsic width / height of the art's viewBox, so a height-only
    /// placement (`height: 140px; width: auto`) gets the right width.
    pub fn aspect(self) -> f32 {
        let svg = crate::assets::bytes(&format!("scenery/{}.svg", self.name())).unwrap_or_default();
        viewbox_aspect(std::str::from_utf8(&svg).unwrap_or("")).unwrap_or(1.0)
    }
}

fn viewbox_aspect(svg: &str) -> Option<f32> {
    let start = svg.find("viewBox=\"")? + 9;
    let end = start + svg[start..].find('"')?;
    let v: Vec<f32> = svg[start..end]
        .split_whitespace()
        .filter_map(|n| n.parse().ok())
        .collect();
    (v.len() == 4 && v[3] > 0.0).then(|| v[2] / v[3])
}

/// Scenery art at a CSS height, width from its aspect ratio.
pub fn scenery(which: Scenery, height: f32) -> Img {
    img(ImageSource::Resource(gpui::Resource::Embedded(
        format!("scenery/{}.svg", which.name()).into(),
    )))
    .h(css(height))
    .w(css(height * which.aspect()))
    .flex_none()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_has_an_asset() {
        for i in Icon::ALL {
            assert!(crate::assets::bytes(&i.path()).is_some(), "{:?}", i);
        }
        for s in Scenery::ALL {
            assert!(s.aspect() > 0.2, "{:?}", s);
        }
    }
}
