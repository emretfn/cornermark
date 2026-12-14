//! A settings page (Swift `SettingsControls.swift`: `FormPage`, `FormCard`, `FormRow`): the
//! title, then groups of rows on cards, each row a title with an optional caption on the leading
//! side and its control on the trailing side, vertically centred.

use cornermark_design::{Role, Theme, radius, space, text as type_};
use rune::{El, Spring, col, el, row, text};

/// The form's sizes in points (Swift `Form`, `FormRow`).
pub mod metrics {
    use cornermark_design::space;

    pub const WINDOW: (f32, f32) = (760.0, 560.0);
    pub const SIDEBAR_WIDTH: f32 = 200.0;
    /// The traffic lights sit in the sidebar's top 44 pt; the first item starts below them.
    pub const SIDEBAR_TOP: f32 = 44.0;
    pub const PAGE_WIDTH: f32 = WINDOW.0 - SIDEBAR_WIDTH;
    pub const CARD_WIDTH: f32 = PAGE_WIDTH - 2.0 * space::S24;
    pub const ROW_MIN_HEIGHT: f32 = 44.0;
    /// The value beside a stepper (Swift `Form.stepper`'s label).
    pub const STEPPER_VALUE_WIDTH: f32 = 72.0;
}

use metrics::*;

/// A caption under a row's title. `danger` draws it in `dangerText`.
pub struct Caption {
    pub text: String,
    pub role: Role,
    pub key: Option<String>,
    /// One line that keeps its start and end (a folder path, Swift `.truncationMode(.middle)`)
    /// instead of wrapping.
    pub middle: bool,
}

impl Caption {
    pub fn new(text: impl Into<String>) -> Caption {
        Caption { text: text.into(), role: Role::TextSecondary, key: None, middle: false }
    }

    /// See [`Caption::middle`].
    pub fn truncate_middle(mut self) -> Caption {
        self.middle = true;
        self
    }

    pub fn role(mut self, role: Role) -> Caption {
        self.role = role;
        self
    }

    pub fn key(mut self, key: impl Into<String>) -> Caption {
        self.key = Some(key.into());
        self
    }
}

/// One row: the title (empty for a row of buttons alone), a caption, the control.
pub struct Row {
    pub title: String,
    pub caption: Option<Caption>,
    pub control: Option<El>,
}

pub fn row_of(title: impl Into<String>, caption: Option<Caption>, control: El) -> Row {
    Row { title: title.into(), caption: caption.filter(|c| !c.text.is_empty()), control: Some(control) }
}

/// A card of rows, with an optional title over it and footer under it.
pub struct Group {
    pub title: Option<String>,
    pub rows: Vec<Row>,
    pub footer: Option<String>,
}

impl Group {
    pub fn new(rows: Vec<Row>) -> Group {
        Group { title: None, rows, footer: None }
    }

    pub fn titled(title: impl Into<String>, rows: Vec<Row>) -> Group {
        Group { title: Some(title.into()), rows, footer: None }
    }

    pub fn footer(mut self, footer: impl Into<String>) -> Group {
        self.footer = Some(footer.into());
        self
    }
}

/// The page: `PAGE_WIDTH` wide, the title, then the groups, s24 around and between.
pub fn page(t: Theme, key: &str, title: String, groups: Vec<Group>) -> El {
    let mut p = col()
        .key(format!("settings.page.{key}"))
        .w(PAGE_WIDTH)
        .padding(space::S24)
        .child(text(title).font(type_::TITLE).color(t.c(Role::TextPrimary)))
        .child(el().h(space::S16));
    let count = groups.len();
    for (i, g) in groups.into_iter().enumerate() {
        if let Some(title) = g.title {
            p = p.child(text(title).font(type_::CAPTION_STRONG).color(t.c(Role::TextSecondary))).child(el().h(space::S6));
        }
        p = p.child(card(t, g.rows).key(format!("settings.card.{key}.{i}")));
        if let Some(footer) = g.footer {
            p = p.child(el().h(space::S6)).child(
                text(footer)
                    .font(type_::CAPTION)
                    .color(t.c(Role::TextSecondary))
                    .wrap()
                    .w(CARD_WIDTH)
                    .key(format!("settings.footer.{key}.{i}")),
            );
        }
        if i + 1 < count {
            p = p.child(el().h(space::S24));
        }
    }
    p
}

/// Rows on the surface colour with a hairline between them that starts s16 in from the leading
/// edge (Swift `FormCard`, `InsetSeparator`).
fn card(t: Theme, rows: Vec<Row>) -> El {
    let mut c = col()
        .w(CARD_WIDTH)
        .fill(t.c(Role::BgSurface))
        .radius(radius::LG)
        .continuous_corners()
        .border(1.0, t.c(Role::Separator))
        .role("group")
        .motion(Spring::NONE)
        .instant_changes();
    for (i, r) in rows.into_iter().enumerate() {
        if i > 0 {
            c = c.child(row().w_full().h(1.0).child(el().w(space::S16)).child(el().grow(1.0).h(1.0).fill(t.c(Role::Separator))));
        }
        c = c.child(form_row(t, r));
    }
    c
}

/// At least 44 tall; the text block s12 from the top and bottom, the control s8, whichever is
/// taller decides (Swift `FormRow.metrics`).
fn form_row(t: Theme, r: Row) -> El {
    let mut texts = col().grow(1.0).min_w(0.0).py(space::S4).gap(space::S2);
    if !r.title.is_empty() {
        texts = texts.child(text(r.title).font(type_::BODY).color(t.c(Role::TextPrimary)).wrap());
    }
    if let Some(c) = r.caption {
        let caption = text(c.text).font(type_::CAPTION).color(t.c(c.role));
        let mut caption = if c.middle { caption.truncate_middle() } else { caption.wrap() };
        if let Some(k) = c.key {
            caption = caption.key(k);
        }
        texts = texts.child(caption);
    }
    let mut line = row().w_full().min_h(ROW_MIN_HEIGHT).px(space::S16).py(space::S8).gap(space::S12).center_y().child(texts);
    if let Some(control) = r.control {
        line = line.child(control);
    }
    line
}

/// Controls side by side, vertically centred (Swift `Form.hstack`).
pub fn hstack(gap: f32, items: impl IntoIterator<Item = El>) -> El {
    let mut r = row().gap(gap).center_y();
    for i in items {
        r = r.child(i);
    }
    r
}
