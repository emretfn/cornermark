//! The read-only parts: `Surface`, `Badge`, `KeyCaps`, `ImageWell`, `Separator` and `label`.

use rune::{El, TextStyle, el, row, text};

use crate::glyph::glyph;
use crate::look::{SurfaceStyle, Tone};
use crate::{Role, Theme, radius, size, space, text as type_};

/// One line of text in a type style and a colour role (Swift `NSTextField.label`).
pub fn label(t: Theme, content: impl Into<String>, style: TextStyle, role: Role) -> El {
    text(content.into()).font(style).color(t.c(role)).truncate()
}

/// The ground of a bar, card or panel: its fill, 1pt inside edge, radius and elevation. The HUD
/// is always dark. Put the content inside with `.child(..)` and size it like any element.
pub struct Surface {
    style: SurfaceStyle,
}

impl Surface {
    pub fn new(style: SurfaceStyle) -> Surface {
        Surface { style }
    }

    pub fn build(self, t: Theme) -> El {
        let t = if self.style == SurfaceStyle::Hud { t.dark() } else { t };
        let look = self.style.look();
        let el = el().fill(t.c(look.fill)).radius(look.radius).continuous_corners().border(1.0, t.c(look.border));
        match look.elevation {
            Some(e) => e.apply(el),
            None => el,
        }
    }
}

/// A status: a glyph and words, so state never rides on colour alone.
pub struct Badge {
    text: String,
    symbol: &'static str,
    tone: Tone,
}

impl Badge {
    pub fn new(text: impl Into<String>, symbol: &'static str, tone: Tone) -> Badge {
        Badge { text: text.into(), symbol, tone }
    }

    pub fn build(self, t: Theme) -> El {
        let (fill, border, ink) = self.tone.look();
        row()
            .h(size::CONTROL_SMALL)
            .center_y()
            .px(space::S8)
            .gap(space::S4)
            .radius(radius::SM)
            .continuous_corners()
            .fill(t.c(fill))
            .border(1.0, t.c(border))
            .role("label")
            .label(self.text.clone())
            .child(glyph(self.symbol, size::ICON_SMALL, t.c(ink)))
            .child(text(self.text).font(type_::CAPTION).color(t.c(ink)).a11y_hidden())
    }
}

/// Keys as caps, one per key combination, such as `⌥←` and `⌥→`. It reads; it does not record.
/// Caps run left to right in every language, as on the keyboard.
pub struct KeyCaps {
    keys: Vec<String>,
    spoken: Option<Vec<String>>,
}

impl KeyCaps {
    pub fn new(keys: impl IntoIterator<Item = impl Into<String>>) -> KeyCaps {
        KeyCaps { keys: keys.into_iter().map(Into::into).collect(), spoken: None }
    }

    /// The keys in words for screen readers, which read symbols such as ⌥ unevenly.
    pub fn spoken(mut self, words: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.spoken = Some(words.into_iter().map(Into::into).collect());
        self
    }

    pub fn build(self, t: Theme) -> El {
        let spoken = self.spoken.unwrap_or_else(|| self.keys.clone()).join(", ");
        let mut caps = row().gap(space::S4).dir(rune::Direction::Ltr).role("text").label(spoken);
        for key in self.keys {
            caps = caps.child(
                el().h(size::CONTROL_SMALL)
                    .min_w(size::CONTROL_SMALL)
                    .px(space::S6)
                    .center()
                    .radius(radius::XS)
                    .continuous_corners()
                    .fill(t.c(Role::BgControl))
                    .border(1.0, t.c(Role::Border))
                    .a11y_hidden()
                    .child(text(key).font(type_::LABEL).color(t.c(Role::TextPrimary))),
            );
        }
        caps
    }
}

/// The well a picture of unknown shape sits in: sunken, rounded, the picture fitted inside and
/// clipped to it, with a faint outline over it. Pictures of different proportions line up.
/// A well never mirrors: it shows a picture.
pub struct ImageWell {
    picture: Option<El>,
    radius: f32,
}

impl ImageWell {
    /// `picture` is the image element, already fitted to the well's size (or `None` for empty).
    pub fn new(picture: Option<El>) -> ImageWell {
        ImageWell { picture, radius: radius::MD }
    }

    pub fn radius(mut self, r: f32) -> Self {
        self.radius = r;
        self
    }

    pub fn build(self, t: Theme) -> El {
        let mut well = el()
            .center()
            .radius(self.radius)
            .continuous_corners()
            .fill(t.c(Role::BgSunken))
            .clip_rounded(self.radius)
            .dir(rune::Direction::Ltr);
        if let Some(p) = self.picture {
            well = well.child(p);
        }
        // The outline goes over the picture.
        well.child(
            el().absolute(0.0, 0.0)
                .w_full()
                .h_full()
                .radius(self.radius)
                .continuous_corners()
                .border(1.0, t.c(Role::ImageOutline))
                .a11y_hidden(),
        )
    }
}

/// A 1pt line between groups: horizontal between rows, vertical between columns.
pub struct Separator {
    vertical: bool,
}

impl Separator {
    pub fn horizontal() -> Separator {
        Separator { vertical: false }
    }

    pub fn vertical() -> Separator {
        Separator { vertical: true }
    }

    pub fn build(self, t: Theme) -> El {
        let line = el().fill(t.c(Role::Separator)).role("separator");
        if self.vertical { line.w(1.0).h_full() } else { line.h(1.0).w_full() }
    }
}
