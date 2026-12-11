//! Cornermark's icons (`DESIGN.md`, "İkonlar"): our own set, drawn the same on macOS and Windows.
//!
//! Every icon sits on a 16-point grid, is drawn with a 1.25-point stroke with round caps and
//! joins (or filled, for the `.fill` forms), and uses `currentColor`, so the element's colour
//! tints it. Each is named after the SF Symbol the Swift app drew in its place and means the same
//! thing, so screens port their names unchanged. An unknown name draws nothing; `tests/glyphs.rs`
//! checks the rule and the catalog. The app icon and the menu bar/tray icon are not part of it.

use rune::{El, Icon, icon};

/// The icon families, in the order DESIGN.md lists them.
pub const FAMILIES: [(&str, &str); 8] = [
    ("capture", "Yakalama"),
    ("record", "Kayıt ve kamera"),
    ("audio", "Ses ve girdi"),
    ("tools", "Editör araçları"),
    ("actions", "Eylemler ve gezinme"),
    ("status", "Durum"),
    ("playback", "Oynatma"),
    ("keys", "Tuşlar"),
];

macro_rules! glyphs {
    ($($family:ident: $name:literal => $body:literal,)*) => {
        static CATALOG: &[Icon] = &[$(Icon { name: concat!("cornermark-", $name), view: 16.0, body: $body },)*];
        const NAMES: &[&str] = &[$($name,)*];
        const FAMILY_OF: &[&str] = &[$(stringify!($family),)*];
    };
}

glyphs! {
    capture: "viewfinder" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><path d="M2 5.5V3.5C2 2.67 2.67 2 3.5 2H5.5M10.5 2H12.5C13.33 2 14 2.67 14 3.5V5.5M14 10.5V12.5C14 13.33 13.33 14 12.5 14H10.5M5.5 14H3.5C2.67 14 2 13.33 2 12.5V10.5"/></g>"#,
    capture: "camera.viewfinder" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><path d="M2 5.5V3.5C2 2.67 2.67 2 3.5 2H5.5M10.5 2H12.5C13.33 2 14 2.67 14 3.5V5.5M14 10.5V12.5C14 13.33 13.33 14 12.5 14H10.5M5.5 14H3.5C2.67 14 2 13.33 2 12.5V10.5"/><path d="M5 6.75C5 6.34 5.34 6 5.75 6H6.5L7.1 5.1H8.9L9.5 6H10.25C10.66 6 11 6.34 11 6.75V10C11 10.41 10.66 10.75 10.25 10.75H5.75C5.34 10.75 5 10.41 5 10Z"/><circle cx="8" cy="8.35" r="1.2"/></g>"#,
    capture: "text.viewfinder" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><path d="M2 5.5V3.5C2 2.67 2.67 2 3.5 2H5.5M10.5 2H12.5C13.33 2 14 2.67 14 3.5V5.5M14 10.5V12.5C14 13.33 13.33 14 12.5 14H10.5M5.5 14H3.5C2.67 14 2 13.33 2 12.5V10.5"/><path d="M5.25 6H10.75M5.25 8H10.75M5.25 10H8.5"/></g>"#,
    capture: "rectangle.dashed" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><path d="M2 5.25V4.25C2 3.56 2.56 3 3.25 3H4.25M6.75 3H9.25M11.75 3H12.75C13.44 3 14 3.56 14 4.25V5.25M14 7.25V8.75M14 10.75V11.75C14 12.44 13.44 13 12.75 13H11.75M9.25 13H6.75M4.25 13H3.25C2.56 13 2 12.44 2 11.75V10.75M2 8.75V7.25"/></g>"#,
    capture: "macwindow" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><rect x="1.75" y="2.75" width="12.5" height="10.5" rx="1.75"/><path d="M1.75 5.75H14.25"/></g>"#,
    capture: "display" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><rect x="1.75" y="2.25" width="12.5" height="8.5" rx="1.25"/><path d="M8 10.75V13.25M5.25 13.75H10.75"/></g>"#,
    capture: "macbook" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><path d="M3 11V4C3 3.45 3.45 3 4 3H12C12.55 3 13 3.45 13 4V11"/><path d="M1.25 11.25H14.75L14.25 12.5C14.1 12.8 13.8 13 13.45 13H2.55C2.2 13 1.9 12.8 1.75 12.5Z"/></g>"#,
    capture: "squareshape.split.3x3" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><rect x="2" y="2" width="12" height="12" rx="1.5"/><path d="M6 2V14M10 2V14M2 6H14M2 10H14"/></g>"#,
    capture: "arrow.up.and.down.text.horizontal" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><path d="M4 2.5V13.5M2 4.5L4 2.5L6 4.5M2 11.5L4 13.5L6 11.5M8.5 5H14M8.5 8H14M8.5 11H12"/></g>"#,
    capture: "arrow.up.and.down.square" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><rect x="2" y="2" width="12" height="12" rx="2"/><path d="M8 4.75V11.25M6 6.75L8 4.75L10 6.75M6 9.25L8 11.25L10 9.25"/></g>"#,
    capture: "timer" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><circle cx="8" cy="9" r="5.25"/><path d="M8 9L10.25 6.75M6.5 1.75H9.5M8 1.75V3.75"/></g>"#,
    capture: "clock" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><circle cx="8" cy="8" r="6"/><path d="M8 4.75V8L10.25 9.5"/></g>"#,
    capture: "qrcode" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><rect x="2" y="2" width="4.5" height="4.5" rx=".75"/><rect x="9.5" y="2" width="4.5" height="4.5" rx=".75"/><rect x="2" y="9.5" width="4.5" height="4.5" rx=".75"/><path d="M9.5 9.5H11V11M13.5 9.5H14V11.5M9.5 13.5H11.5M13.5 13.5H14"/></g>"#,
    capture: "photo" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><rect x="1.75" y="2.75" width="12.5" height="10.5" rx="1.75"/><path d="M1.75 11L5.5 7.25L8.5 10.25L10.25 8.5L14.25 12.5"/><circle cx="10.75" cy="5.75" r="1"/></g>"#,
    capture: "photo.artframe" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><rect x="1.75" y="1.75" width="12.5" height="12.5" rx="1.5"/><rect x="4.25" y="4.25" width="7.5" height="7.5" rx=".5"/><path d="M4.25 10.25L6.5 8L8.25 9.75L9.5 8.5L11.75 10.75"/></g>"#,
    capture: "photo.stack" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><rect x="1.75" y="4.75" width="10.5" height="9" rx="1.5"/><path d="M4 2.25H12.25C13.21 2.25 14 3.04 14 4V11.25"/><path d="M1.75 12L5 8.75L7.5 11.25L8.75 10L12.25 13.5"/></g>"#,
    capture: "photo.stack.fill" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><path d="M4 2.25H12.25C13.21 2.25 14 3.04 14 4V11.25"/></g><g fill="currentColor"><path d="M3 4.25H11C11.83 4.25 12.5 4.92 12.5 5.75V12.75C12.5 13.58 11.83 14.25 11 14.25H3C2.17 14.25 1.5 13.58 1.5 12.75V5.75C1.5 4.92 2.17 4.25 3 4.25Z"/></g>"#,
    capture: "film" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><rect x="2.25" y="1.75" width="11.5" height="12.5" rx="1.5"/><path d="M5 1.75V14.25M11 1.75V14.25M2.25 5H5M2.25 8H5M2.25 11H5M11 5H13.75M11 8H13.75M11 11H13.75"/></g>"#,
    record: "record.circle" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><circle cx="8" cy="8" r="6"/></g><g fill="currentColor"><circle cx="8" cy="8" r="3"/></g>"#,
    record: "record.circle.fill" => r#"<g fill="currentColor"><path fill-rule="evenodd" d="M8 1.5A6.5 6.5 0 1 1 8 14.5A6.5 6.5 0 1 1 8 1.5ZM8 4.25A3.75 3.75 0 1 0 8 11.75A3.75 3.75 0 1 0 8 4.25Z"/><circle cx="8" cy="8" r="2.75"/></g>"#,
    record: "stop.circle" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><circle cx="8" cy="8" r="6"/></g><g fill="currentColor"><rect x="5.5" y="5.5" width="5" height="5" rx="1"/></g>"#,
    record: "video.fill" => r#"<g fill="currentColor"><rect x="1.25" y="4" width="9.5" height="8" rx="1.75"/><path d="M11.5 7L14.1 5.15C14.4 4.95 14.75 5.15 14.75 5.5V10.5C14.75 10.85 14.4 11.05 14.1 10.85L11.5 9Z"/></g>"#,
    record: "video.slash" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><path d="M10.25 10.75V11C10.25 11.55 9.8 12 9.25 12H3C2.31 12 1.75 11.44 1.75 10.75V5.25C1.75 4.56 2.31 4 3 4H3.25M6.5 4H9C9.69 4 10.25 4.56 10.25 5.25V7.75M10.75 7.25L14.25 5V11L10.75 8.75"/><path d="M2.5 2.5L13.5 13.5"/></g>"#,
    record: "web.camera" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><circle cx="8" cy="6.5" r="4.75"/><circle cx="8" cy="6.5" r="1.75"/><path d="M5.5 10.75L4.5 14.25H11.5L10.5 10.75"/></g>"#,
    record: "camera" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><path d="M2 5.25C2 4.56 2.56 4 3.25 4H4.75L5.75 2.5H10.25L11.25 4H12.75C13.44 4 14 4.56 14 5.25V11.75C14 12.44 13.44 13 12.75 13H3.25C2.56 13 2 12.44 2 11.75Z"/><circle cx="8" cy="8.25" r="2.5"/></g>"#,
    record: "flashlight.on.fill" => r#"<g fill="currentColor"><path d="M5.5 6.25H10.5L9.5 9V14C9.5 14.41 9.16 14.75 8.75 14.75H7.25C6.84 14.75 6.5 14.41 6.5 14V9Z"/><rect x="5.5" y="4.5" width="5" height="1.25" rx=".5"/></g><g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><path d="M8 1.25V2.75M4.25 2.25L5 3.25M11.75 2.25L11 3.25"/></g>"#,
    record: "lock.shield" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><path d="M8 1.75L13 3.5V7.5C13 10.5 10.9 12.9 8 14.25C5.1 12.9 3 10.5 3 7.5V3.5Z"/><rect x="5.75" y="7.25" width="4.5" height="3.5" rx=".75"/><path d="M6.75 7.25V6.25C6.75 5.56 7.31 5 8 5C8.69 5 9.25 5.56 9.25 6.25V7.25"/></g>"#,
    audio: "mic" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><rect x="5.75" y="1.75" width="4.5" height="7.5" rx="2.25"/><path d="M3.5 7.5C3.5 10 5.5 11.75 8 11.75C10.5 11.75 12.5 10 12.5 7.5M8 11.75V14.25M5.75 14.25H10.25"/></g>"#,
    audio: "mic.fill" => r#"<g fill="currentColor"><rect x="5.75" y="1.75" width="4.5" height="7.5" rx="2.25" /></g><g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><path d="M3.5 7.5C3.5 10 5.5 11.75 8 11.75C10.5 11.75 12.5 10 12.5 7.5M8 11.75V14.25M5.75 14.25H10.25"/></g>"#,
    audio: "mic.slash" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><path d="M10.25 6.75V4C10.25 2.76 9.24 1.75 8 1.75C6.95 1.75 6.07 2.47 5.82 3.44M5.75 6.25V7C5.75 8.24 6.76 9.25 8 9.25C8.42 9.25 8.81 9.13 9.15 8.94"/><path d="M12.5 7.5C12.5 8.4 12.24 9.23 11.79 9.93M10.3 11.2C9.62 11.55 8.84 11.75 8 11.75C5.5 11.75 3.5 10 3.5 7.5M8 11.75V14.25M5.75 14.25H10.25"/><path d="M2.5 2.5L13.5 13.5"/></g>"#,
    audio: "mic.slash.fill" => r#"<g fill="currentColor"><path d="M10.25 7.15V4C10.25 2.76 9.24 1.75 8 1.75C6.92 1.75 6.02 2.51 5.8 3.53Z"/><path d="M5.75 6.4V7C5.75 8.24 6.76 9.25 8 9.25C8.37 9.25 8.72 9.16 9.03 9.01Z"/></g><g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><path d="M12.5 7.5C12.5 8.4 12.24 9.23 11.79 9.93M10.3 11.2C9.62 11.55 8.84 11.75 8 11.75C5.5 11.75 3.5 10 3.5 7.5M8 11.75V14.25M5.75 14.25H10.25"/><path d="M2.5 2.5L13.5 13.5"/></g>"#,
    audio: "speaker.wave.2" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><path d="M2.25 6.25H4.5L7.75 3.5V12.5L4.5 9.75H2.25Z"/><path d="M10 6.25C10.5 6.75 10.75 7.35 10.75 8C10.75 8.65 10.5 9.25 10 9.75M11.9 4.4C12.85 5.35 13.4 6.6 13.4 8C13.4 9.4 12.85 10.65 11.9 11.6"/></g>"#,
    audio: "speaker.wave.2.fill" => r#"<g fill="currentColor"><path d="M2.25 5.6H4.5L7.75 2.9V13.1L4.5 10.4H2.25C1.9 10.4 1.6 10.1 1.6 9.75V6.25C1.6 5.9 1.9 5.6 2.25 5.6Z"/></g><g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><path d="M10 6.25C10.5 6.75 10.75 7.35 10.75 8C10.75 8.65 10.5 9.25 10 9.75M11.9 4.4C12.85 5.35 13.4 6.6 13.4 8C13.4 9.4 12.85 10.65 11.9 11.6"/></g>"#,
    audio: "speaker.slash" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><path d="M2.25 6.25H4.5L7.75 3.5V12.5L4.5 9.75H2.25Z"/><path d="M10.5 6L14 9.5M14 6L10.5 9.5"/></g>"#,
    audio: "speaker.slash.fill" => r#"<g fill="currentColor"><path d="M2.25 5.6H4.5L7.75 2.9V13.1L4.5 10.4H2.25C1.9 10.4 1.6 10.1 1.6 9.75V6.25C1.6 5.9 1.9 5.6 2.25 5.6Z"/></g><g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><path d="M10.5 6L14 9.5M14 6L10.5 9.5"/></g>"#,
    audio: "keyboard" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><rect x="1.5" y="3.75" width="13" height="8.5" rx="1.5"/><path d="M4 6.5H4.01M6.67 6.5H6.68M9.33 6.5H9.34M12 6.5H12.01M4 9H4.01M12 9H12.01M6 9.75H10"/></g>"#,
    audio: "keyboard.fill" => r#"<g fill="currentColor"><path fill-rule="evenodd" d="M2.75 3.25H13.25C14.08 3.25 14.75 3.92 14.75 4.75V11.25C14.75 12.08 14.08 12.75 13.25 12.75H2.75C1.92 12.75 1.25 12.08 1.25 11.25V4.75C1.25 3.92 1.92 3.25 2.75 3.25ZM3.5 5.75V7H4.75V5.75ZM6.1 5.75V7H7.35V5.75ZM8.7 5.75V7H9.95V5.75ZM11.25 5.75V7H12.5V5.75ZM3.5 8.25V9.5H4.75V8.25ZM11.25 8.25V9.5H12.5V8.25ZM5.75 9.25V10.5H10.25V9.25Z"/></g>"#,
    audio: "cursorarrow.click" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><path d="M6 5.25L12.5 11L9.6 11.3L11.1 14.25L9.85 14.85L8.35 11.85L6 13.9Z"/><path d="M4.5 1.75V3.25M1.75 4.5H3.25M2.4 2.4L3.4 3.4M6.6 2.4L5.6 3.4"/></g>"#,
    audio: "cursorarrow.click.2" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><path d="M6 5.25L12.5 11L9.6 11.3L11.1 14.25L9.85 14.85L8.35 11.85L6 13.9Z"/><path d="M2.25 6.25A3.75 3.75 0 0 1 8.25 2.75M3.9 6.6A2 2 0 0 1 6.75 4.25"/></g>"#,
    audio: "cursorarrow" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><path d="M4 2.25L12 9.25L8.35 9.6L10.25 13.4L8.75 14.1L6.85 10.25L4 12.75Z"/></g>"#,
    audio: "cursorarrow.slash" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><path d="M4 4.4V12.75L6.85 10.25L8.75 14.1L10.25 13.4L9.3 11.5M10.4 9.5L12 9.25L6.3 4.25"/><path d="M2.5 2.5L13.5 13.5"/></g>"#,
    audio: "hand.draw" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><path d="M5.5 8.5V3.25C5.5 2.56 6.06 2 6.75 2C7.44 2 8 2.56 8 3.25V7.5M8 6.75C8 6.06 8.56 5.5 9.25 5.5C9.94 5.5 10.5 6.06 10.5 6.75V8M10.5 7.75C10.5 7.06 11.06 6.5 11.75 6.5C12.44 6.5 13 7.06 13 7.75V10.25C13 12.46 11.21 14.25 9 14.25H8.5C6.85 14.25 5.6 13.4 4.75 12L3.1 9.25C2.75 8.65 3 7.9 3.6 7.65C4.1 7.45 4.65 7.6 4.95 8.05L5.5 8.75"/></g>"#,
    tools: "arrow.up.right" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><path d="M3.75 12.25L12.25 3.75M6 3.75H12.25V10"/></g>"#,
    tools: "arrow.up.left" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><path d="M12.25 12.25L3.75 3.75M10 3.75H3.75V10"/></g>"#,
    tools: "line.diagonal" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><path d="M3.5 12.5L12.5 3.5"/></g>"#,
    tools: "rectangle" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><rect x="2" y="3.25" width="12" height="9.5" rx="1.5"/></g>"#,
    tools: "rectangle.fill" => r#"<g fill="currentColor"><rect x="1.5" y="2.75" width="13" height="10.5" rx="1.75"/></g>"#,
    tools: "square" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><rect x="2.5" y="2.5" width="11" height="11" rx="1.75"/></g>"#,
    tools: "circle" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><circle cx="8" cy="8" r="6"/></g>"#,
    tools: "circle.fill" => r#"<g fill="currentColor"><circle cx="8" cy="8" r="6.5"/></g>"#,
    tools: "textformat" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><path d="M1.75 12.5L4.75 4L7.75 12.5M2.75 9.75H6.75"/><circle cx="11.75" cy="10" r="2.5"/><path d="M14.25 7.5V12.5"/></g>"#,
    tools: "1.circle" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><circle cx="8" cy="8" r="6"/><path d="M6.75 6.1L8.25 5V11M6.5 11H10"/></g>"#,
    tools: "pencil.tip" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><path d="M8 1.75L11.75 10.25V14.25H4.25V10.25Z"/><path d="M6.35 6L9.65 6M4.25 10.25H11.75"/></g>"#,
    tools: "pencil.tip.crop.circle" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><circle cx="8" cy="8" r="6"/><path d="M8 4L10.25 9.25V11.5H5.75V9.25Z"/></g>"#,
    tools: "highlighter" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><path d="M9.75 2L13.5 5.75L7.25 12L4 8.75Z"/><path d="M4 8.75L2.75 10V11.5L1.75 12.5V14.25H4.5L5.25 13.25H6L7.25 12"/></g>"#,
    tools: "crop" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><path d="M4.25 1.75V11.75H14.25M1.75 4.25H11.75V14.25"/></g>"#,
    tools: "eyedropper" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><path d="M10.25 2.75C11 2 12.25 2 13 2.75L13.25 3C14 3.75 14 5 13.25 5.75L11.75 7.25L8.75 4.25Z"/><path d="M9.75 5.25L3.25 11.75L2.75 13.25L4.25 12.75L10.75 6.25M7.75 3.25L12.75 8.25"/></g>"#,
    tools: "scissors" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><circle cx="4.25" cy="4.25" r="2"/><circle cx="4.25" cy="11.75" r="2"/><path d="M5.85 5.5L14 12.5M5.85 10.5L14 3.5"/></g>"#,
    tools: "sparkles" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><path d="M6.5 2.5C6.8 5.2 7.8 6.2 10.5 6.5C7.8 6.8 6.8 7.8 6.5 10.5C6.2 7.8 5.2 6.8 2.5 6.5C5.2 6.2 6.2 5.2 6.5 2.5Z"/><path d="M11.75 9.5C11.9 11 12.5 11.6 14 11.75C12.5 11.9 11.9 12.5 11.75 14C11.6 12.5 11 11.9 9.5 11.75C11 11.6 11.6 11 11.75 9.5Z"/></g>"#,
    tools: "star" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><path d="M8 1.75L9.85 5.6L14 6.15L10.95 9L11.75 13.15L8 11.1L4.25 13.15L5.05 9L2 6.15L6.15 5.6Z"/></g>"#,
    tools: "paintpalette" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><path d="M8 1.75C4.55 1.75 1.75 4.4 1.75 7.75C1.75 11.1 4.55 14.25 7.75 14.25C8.75 14.25 9.25 13.65 9.25 12.9C9.25 11.9 8.25 11.6 8.25 10.6C8.25 9.85 8.85 9.25 9.6 9.25H11.5C13.05 9.25 14.25 8.05 14.25 6.5C14.25 3.85 11.5 1.75 8 1.75Z"/><path d="M4.75 7.75H4.76M6.5 4.75H6.51M9.75 4.25H9.76M11.75 6.25H11.76"/></g>"#,
    tools: "drop.halffull" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><path d="M8 1.75C8 1.75 3.5 6.6 3.5 9.75C3.5 12.24 5.51 14.25 8 14.25C10.49 14.25 12.5 12.24 12.5 9.75C12.5 6.6 8 1.75 8 1.75Z"/></g><g fill="currentColor"><path d="M3.85 9.75H12.15C12.15 12.04 10.29 13.65 8 13.65C5.71 13.65 3.85 12.04 3.85 9.75Z"/></g>"#,
    tools: "rotate.right" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><path d="M9.25 1.5L11.25 3.25L9.25 5"/><path d="M11 3.25H7C4.65 3.25 2.75 5.15 2.75 7.5"/><rect x="5" y="7.25" width="8.25" height="6.75" rx="1.25"/></g>"#,
    tools: "arrow.left.and.right.righttriangle.left.righttriangle.right" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><path d="M7 4.75V12.75H2.25Z"/><path d="M9 4.75V12.75H13.75Z"/><path d="M4.75 2.25H11.25M10 1L11.25 2.25L10 3.5M6 1L4.75 2.25L6 3.5"/></g>"#,
    tools: "arrow.up.and.down.righttriangle.up.righttriangle.down" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><path d="M11.25 7H3.25V2.25Z"/><path d="M11.25 9H3.25V13.75Z"/><path d="M13.75 4.75V11.25M12.5 6L13.75 4.75L15 6M12.5 10L13.75 11.25L15 10"/></g>"#,
    tools: "minus" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><path d="M3.5 8H12.5"/></g>"#,
    tools: "plus" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><path d="M8 3.5V12.5M3.5 8H12.5"/></g>"#,
    tools: "plus.magnifyingglass" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><circle cx="7" cy="7" r="4.75"/><path d="M10.5 10.5L14 14M7 4.75V9.25M4.75 7H9.25"/></g>"#,
    tools: "arrow.up.left.and.down.right.magnifyingglass" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><circle cx="7" cy="7" r="4.75"/><path d="M10.5 10.5L14 14M5 6.5V5H6.5M9 7.5V9H7.5M5 5L9 9"/></g>"#,
    actions: "arrow.up.left.and.arrow.down.right" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><path d="M2.75 7V2.75H7M2.75 2.75L6.75 6.75M13.25 9V13.25H9M13.25 13.25L9.25 9.25"/></g>"#,
    actions: "arrow.down.right.and.arrow.up.left" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><path d="M2.5 6.75H6.75V2.5M6.75 6.75L2.5 2.5M13.5 9.25H9.25V13.5M9.25 9.25L13.5 13.5"/></g>"#,
    actions: "arrow.up.left.and.down.right.and.arrow.up.right.and.down.left" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><path d="M2.25 5.5V2.25H5.5M2.25 2.25L5.75 5.75M13.75 5.5V2.25H10.5M13.75 2.25L10.25 5.75M2.25 10.5V13.75H5.5M2.25 13.75L5.75 10.25M13.75 10.5V13.75H10.5M13.75 13.75L10.25 10.25"/></g>"#,
    actions: "arrow.uturn.backward" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><path d="M5.25 3.5L2.25 6.5L5.25 9.5M2.25 6.5H10.25C12.18 6.5 13.75 8.07 13.75 10C13.75 11.93 12.18 13.5 10.25 13.5H7.5"/></g>"#,
    actions: "arrow.uturn.forward" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><path d="M10.75 3.5L13.75 6.5L10.75 9.5M13.75 6.5H5.75C3.82 6.5 2.25 8.07 2.25 10C2.25 11.93 3.82 13.5 5.75 13.5H8.5"/></g>"#,
    actions: "arrow.uturn.backward.circle.fill" => r#"<g fill="currentColor"><path fill-rule="evenodd" d="M8 1.5A6.5 6.5 0 1 1 8 14.5A6.5 6.5 0 1 1 8 1.5ZM6.4 4.6L3.9 7.1L6.4 9.6L7.28 8.72L6.29 7.73H9.25C10.08 7.73 10.75 8.4 10.75 9.23C10.75 10.06 10.08 10.73 9.25 10.73H7.75V11.98H9.25C10.77 11.98 12 10.75 12 9.23C12 7.71 10.77 6.48 9.25 6.48H6.29L7.28 5.48Z"/></g>"#,
    actions: "arrow.counterclockwise" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><path d="M3.25 2.5V5.75H6.5"/><path d="M3.5 5.5A5.25 5.25 0 1 1 3 9.5"/></g>"#,
    actions: "arrow.triangle.2.circlepath" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><path d="M2.75 7.25A5.25 5.25 0 0 1 12.2 5L13.25 6.25M13.25 3V6.25H10"/><path d="M13.25 8.75A5.25 5.25 0 0 1 3.8 11L2.75 9.75M2.75 13V9.75H6"/></g>"#,
    actions: "arrow.down.circle" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><circle cx="8" cy="8" r="6"/><path d="M8 4.75V11.25M5.25 8.5L8 11.25L10.75 8.5"/></g>"#,
    actions: "arrow.down.circle.fill" => r#"<g fill="currentColor"><path fill-rule="evenodd" d="M8 1.5A6.5 6.5 0 1 1 8 14.5A6.5 6.5 0 1 1 8 1.5ZM7.38 4.5V9.74L5.69 8.06L4.81 8.94L8 12.13L11.19 8.94L10.31 8.06L8.63 9.74V4.5Z"/></g>"#,
    actions: "doc.on.doc" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><rect x="5.25" y="4.75" width="8" height="9.5" rx="1.5"/><path d="M3.25 11.25C2.84 11.25 2.5 10.91 2.5 10.5V3.25C2.5 2.42 3.17 1.75 4 1.75H9.25C9.66 1.75 10 2.09 10 2.5"/></g>"#,
    actions: "square.and.arrow.down" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><path d="M5.5 5.5H4.25C3.56 5.5 3 6.06 3 6.75V12.75C3 13.44 3.56 14 4.25 14H11.75C12.44 14 13 13.44 13 12.75V6.75C13 6.06 12.44 5.5 11.75 5.5H10.5M8 1.75V10.25M5.5 7.75L8 10.25L10.5 7.75"/></g>"#,
    actions: "square.and.arrow.up" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><path d="M5.5 6H4.25C3.56 6 3 6.56 3 7.25V12.75C3 13.44 3.56 14 4.25 14H11.75C12.44 14 13 13.44 13 12.75V7.25C13 6.56 12.44 6 11.75 6H10.5M8 9.75V1.75M5.5 4.25L8 1.75L10.5 4.25"/></g>"#,
    actions: "folder" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><path d="M1.75 4.25C1.75 3.42 2.42 2.75 3.25 2.75H6.25L7.75 4.5H12.75C13.58 4.5 14.25 5.17 14.25 6V11.75C14.25 12.58 13.58 13.25 12.75 13.25H3.25C2.42 13.25 1.75 12.58 1.75 11.75Z"/></g>"#,
    actions: "trash" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><path d="M2.5 4H13.5M6 4V2.5H10V4M3.75 4L4.5 13.25C4.55 13.82 5.03 14.25 5.6 14.25H10.4C10.97 14.25 11.45 13.82 11.5 13.25L12.25 4M6.75 6.75V11.5M9.25 6.75V11.5"/></g>"#,
    actions: "pin" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><path d="M5.5 1.75H10.5M6.25 1.75V6.25L4.25 8.75V9.75H11.75V8.75L9.75 6.25V1.75M8 9.75V14.25"/></g>"#,
    actions: "lock.fill" => r#"<g fill="currentColor"><rect x="3" y="7" width="10" height="7.5" rx="1.75"/></g><g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><path d="M5.25 7V5C5.25 3.48 6.48 2.25 8 2.25C9.52 2.25 10.75 3.48 10.75 5V7"/></g>"#,
    actions: "lock.open" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><rect x="3.25" y="7.25" width="9.5" height="7" rx="1.5"/><path d="M5.25 7.25V5C5.25 3.48 6.48 2.25 8 2.25C9.21 2.25 10.24 3.03 10.6 4.12"/></g>"#,
    actions: "eye" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><path d="M1.5 8C2.9 5.1 5.25 3.5 8 3.5C10.75 3.5 13.1 5.1 14.5 8C13.1 10.9 10.75 12.5 8 12.5C5.25 12.5 2.9 10.9 1.5 8Z"/><circle cx="8" cy="8" r="2.1"/></g>"#,
    actions: "eye.slash" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><path d="M6.15 3.75C6.75 3.6 7.36 3.5 8 3.5C10.75 3.5 13.1 5.1 14.5 8C14.05 8.95 13.5 9.75 12.85 10.4M10.45 11.95C9.7 12.3 8.87 12.5 8 12.5C5.25 12.5 2.9 10.9 1.5 8C2.15 6.65 3 5.6 4 4.85M6.55 6.55A2.1 2.1 0 0 0 9.45 9.45"/><path d="M2.5 2.5L13.5 13.5"/></g>"#,
    actions: "slider.horizontal.3" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><path d="M2 4H5M8 4H14M2 8H9M12 8H14M2 12H4M7 12H14"/><circle cx="6.5" cy="4" r="1.5"/><circle cx="10.5" cy="8" r="1.5"/><circle cx="5.5" cy="12" r="1.5"/></g>"#,
    actions: "gearshape" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><circle cx="8" cy="8" r="2.1"/><path d="M6.9 1.75H9.1L9.5 3.45L10.8 4.2L12.5 3.6L13.6 5.5L12.3 6.7V8.2L13.6 9.5L12.5 11.4L10.8 10.8L9.5 11.55L9.1 13.25H6.9L6.5 11.55L5.2 10.8L3.5 11.4L2.4 9.5L3.7 8.2V6.7L2.4 5.5L3.5 3.6L5.2 4.2L6.5 3.45Z"/></g>"#,
    actions: "command" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><path d="M6 6H10V10H6ZM6 6V4.5C6 3.4 5.1 2.5 4 2.5C2.9 2.5 2 3.4 2 4.5C2 5.6 2.9 6 4 6ZM10 6V4.5C10 3.4 10.9 2.5 12 2.5C13.1 2.5 14 3.4 14 4.5C14 5.6 13.1 6 12 6ZM6 10V11.5C6 12.6 5.1 13.5 4 13.5C2.9 13.5 2 12.6 2 11.5C2 10.4 2.9 10 4 10ZM10 10V11.5C10 12.6 10.9 13.5 12 13.5C13.1 13.5 14 12.6 14 11.5C14 10.4 13.1 10 12 10Z"/></g>"#,
    actions: "rectangle.stack" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><rect x="2" y="6" width="12" height="8" rx="1.5"/><path d="M3.5 3.75H12.5M5 1.75H11"/></g>"#,
    actions: "power" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><path d="M8 1.75V7.75M4.75 3.75A5.25 5.25 0 1 0 11.25 3.75"/></g>"#,
    actions: "wind" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><path d="M1.75 6H10.25C11.35 6 12.25 5.1 12.25 4C12.25 2.9 11.35 2 10.25 2C9.4 2 8.68 2.53 8.4 3.28M1.75 9.25H12.5C13.47 9.25 14.25 10.03 14.25 11C14.25 11.97 13.47 12.75 12.5 12.75C11.75 12.75 11.1 12.27 10.86 11.6M1.75 12.5H7"/></g>"#,
    actions: "chevron.down" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><path d="M4 6.25L8 10.25L12 6.25"/></g>"#,
    actions: "chevron.up" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><path d="M4 9.75L8 5.75L12 9.75"/></g>"#,
    actions: "chevron.left" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><path d="M9.75 4L5.75 8L9.75 12"/></g>"#,
    actions: "chevron.right" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><path d="M6.25 4L10.25 8L6.25 12"/></g>"#,
    actions: "xmark" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><path d="M4 4L12 12M12 4L4 12"/></g>"#,
    actions: "checkmark" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><path d="M3.5 8.5L6.5 11.5L12.5 4.75"/></g>"#,
    status: "checkmark.circle" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><circle cx="8" cy="8" r="6"/><path d="M5 8.25L7 10.25L11 5.75"/></g>"#,
    status: "checkmark.circle.fill" => r#"<g fill="currentColor"><path fill-rule="evenodd" d="M8 1.5A6.5 6.5 0 1 1 8 14.5A6.5 6.5 0 1 1 8 1.5ZM10.53 5.33L7 9.3L5.44 7.81L4.56 8.69L7.05 11.07L11.47 6.17Z"/></g>"#,
    status: "xmark.circle" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><circle cx="8" cy="8" r="6"/><path d="M5.75 5.75L10.25 10.25M10.25 5.75L5.75 10.25"/></g>"#,
    status: "info.circle" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><circle cx="8" cy="8" r="6"/><path d="M8 7.25V11.25M8 4.85V4.86"/></g>"#,
    status: "questionmark.circle" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><circle cx="8" cy="8" r="6"/><path d="M6.25 6.25C6.25 5.28 7.03 4.5 8 4.5C8.97 4.5 9.75 5.28 9.75 6.25C9.75 7.5 8 7.6 8 9M8 11.15V11.16"/></g>"#,
    status: "exclamationmark.triangle" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><path d="M8 2.25L14.25 13.25H1.75Z"/><path d="M8 6.25V9.25M8 11.35V11.36"/></g>"#,
    status: "exclamationmark.triangle.fill" => r#"<g fill="currentColor"><path fill-rule="evenodd" d="M7.13 1.9C7.52 1.23 8.48 1.23 8.87 1.9L14.85 12.4C15.23 13.07 14.75 13.9 13.98 13.9H2.02C1.25 13.9 0.77 13.07 1.15 12.4ZM7.38 5.75V9.6H8.63V5.75ZM8 10.75A.8 .8 0 1 0 8 12.35A.8 .8 0 1 0 8 10.75Z"/></g>"#,
    status: "exclamationmark.octagon" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><path d="M5.4 1.75H10.6L14.25 5.4V10.6L10.6 14.25H5.4L1.75 10.6V5.4Z"/><path d="M8 4.75V8.75M8 11.1V11.11"/></g>"#,
    status: "circle.slash" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><circle cx="8" cy="8" r="6"/><path d="M3.75 12.25L12.25 3.75"/></g>"#,
    playback: "play.fill" => r#"<g fill="currentColor"><path d="M4.5 2.9C4.5 2.3 5.15 1.95 5.65 2.28L13 7.38C13.43 7.68 13.43 8.32 13 8.62L5.65 13.72C5.15 14.05 4.5 13.7 4.5 13.1Z"/></g>"#,
    playback: "pause.fill" => r#"<g fill="currentColor"><rect x="3.75" y="2.5" width="3" height="11" rx=".9"/><rect x="9.25" y="2.5" width="3" height="11" rx=".9"/></g>"#,
    playback: "backward.end.fill" => r#"<g fill="currentColor"><rect x="2.75" y="3" width="2" height="10" rx=".75"/><path d="M13.25 3.6C13.25 3.04 12.62 2.71 12.16 3.03L5.8 7.43C5.4 7.71 5.4 8.29 5.8 8.57L12.16 12.97C12.62 13.29 13.25 12.96 13.25 12.4Z"/></g>"#,
    playback: "forward.end.fill" => r#"<g fill="currentColor"><rect x="11.25" y="3" width="2" height="10" rx=".75"/><path d="M2.75 3.6C2.75 3.04 3.38 2.71 3.84 3.03L10.2 7.43C10.6 7.71 10.6 8.29 10.2 8.57L3.84 12.97C3.38 13.29 2.75 12.96 2.75 12.4Z"/></g>"#,
    keys: "key.command" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><path d="M6 6H10V10H6ZM6 6V4.5C6 3.4 5.1 2.5 4 2.5C2.9 2.5 2 3.4 2 4.5C2 5.6 2.9 6 4 6ZM10 6V4.5C10 3.4 10.9 2.5 12 2.5C13.1 2.5 14 3.4 14 4.5C14 5.6 13.1 6 12 6ZM6 10V11.5C6 12.6 5.1 13.5 4 13.5C2.9 13.5 2 12.6 2 11.5C2 10.4 2.9 10 4 10ZM10 10V11.5C10 12.6 10.9 13.5 12 13.5C13.1 13.5 14 12.6 14 11.5C14 10.4 13.1 10 12 10Z"/></g>"#,
    keys: "key.option" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><path d="M2 4.5H5.5L10 11.5H14"/><path d="M9.5 4.5H14"/></g>"#,
    keys: "key.control" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><path d="M3.5 9.5L8 5L12.5 9.5"/></g>"#,
    keys: "key.shift" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><path d="M8 2.25L13.75 8.25H10.75V13.5H5.25V8.25H2.25Z"/></g>"#,
    keys: "key.return" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><path d="M13 3V7.25C13 8.35 12.1 9.25 11 9.25H3.25"/><path d="M6.25 6.25L3.25 9.25L6.25 12.25"/></g>"#,
    keys: "key.enter" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><path d="M13 3.5V9.75H3.25"/><path d="M6 7L3.25 9.75L6 12.5"/></g>"#,
    keys: "key.escape" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><path d="M8.75 2.3A5.75 5.75 0 1 1 2.3 8.75"/><path d="M2.5 2.5L7.25 7.25"/><path d="M2.5 2.5H6M2.5 2.5V6"/></g>"#,
    keys: "key.delete" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><path d="M5.5 3.5H13C13.55 3.5 14 3.95 14 4.5V11.5C14 12.05 13.55 12.5 13 12.5H5.5L1.75 8Z"/><path d="M7.5 6L11 9.5M11 6L7.5 9.5"/></g>"#,
    keys: "key.forwarddelete" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><path d="M10.5 3.5H3C2.45 3.5 2 3.95 2 4.5V11.5C2 12.05 2.45 12.5 3 12.5H10.5L14.25 8Z"/><path d="M5 6L8.5 9.5M8.5 6L5 9.5"/></g>"#,
    keys: "key.tab" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><path d="M2 8H12.25"/><path d="M8.75 4.5L12.25 8L8.75 11.5"/><path d="M14 3.5V12.5"/></g>"#,
    keys: "key.left" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><path d="M13.5 8H2.5"/><path d="M6.5 4L2.5 8L6.5 12"/></g>"#,
    keys: "key.right" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><path d="M2.5 8H13.5"/><path d="M9.5 4L13.5 8L9.5 12"/></g>"#,
    keys: "key.up" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><path d="M8 13.5V2.5"/><path d="M4 6.5L8 2.5L12 6.5"/></g>"#,
    keys: "key.down" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><path d="M8 2.5V13.5"/><path d="M4 9.5L8 13.5L12 9.5"/></g>"#,
    keys: "key.home" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><path d="M12.5 12.5L3.5 3.5"/><path d="M3.5 9V3.5H9"/></g>"#,
    keys: "key.end" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><path d="M3.5 3.5L12.5 12.5"/><path d="M12.5 7V12.5H7"/></g>"#,
    keys: "key.pageup" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><path d="M8 2.5V13.5"/><path d="M4.5 6L8 2.5L11.5 6"/><path d="M5.5 9H10.5M5.5 11.5H10.5"/></g>"#,
    keys: "key.pagedown" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><path d="M8 13.5V2.5"/><path d="M4.5 10L8 13.5L11.5 10"/><path d="M5.5 7H10.5M5.5 4.5H10.5"/></g>"#,
    keys: "key.space" => r#"<g fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"><path d="M2.5 9V12H13.5V9"/></g>"#,
}

/// The key glyph a shortcut label draws for `symbol`, such as `⌘` → `key.command`. Shortcut
/// labels never draw these characters from a font: the faces lack them or space them badly.
pub fn key_symbol(symbol: char) -> Option<&'static str> {
    Some(match symbol {
        '\u{2318}' => "key.command",
        '\u{2325}' => "key.option",
        '\u{2303}' => "key.control",
        '\u{21E7}' => "key.shift",
        '\u{21A9}' => "key.return",
        '\u{23CE}' => "key.enter",
        '\u{238B}' => "key.escape",
        '\u{232B}' => "key.delete",
        '\u{2326}' => "key.forwarddelete",
        '\u{21E5}' => "key.tab",
        '\u{2190}' => "key.left",
        '\u{2192}' => "key.right",
        '\u{2191}' => "key.up",
        '\u{2193}' => "key.down",
        '\u{2196}' => "key.home",
        '\u{2198}' => "key.end",
        '\u{21DE}' => "key.pageup",
        '\u{21DF}' => "key.pagedown",
        '\u{2423}' => "key.space",
        _ => return None,
    })
}

/// The family of each icon, in catalog order: `(family, name)`.
pub fn catalog() -> impl Iterator<Item = (&'static str, &'static str, &'static Icon)> {
    FAMILY_OF.iter().zip(NAMES).zip(CATALOG).map(|((f, n), i)| (*f, *n, i))
}

/// Every name the catalog draws.
pub fn names() -> &'static [&'static str] {
    NAMES
}

/// The outline for the SF Symbol `name`, if the catalog has it.
pub fn named(name: &str) -> Option<&'static Icon> {
    NAMES.iter().position(|n| *n == name).map(|i| &CATALOG[i])
}

/// The symbol that points the same way in reading order: in a right-to-left language
/// `chevron.right` becomes `chevron.left` and `arrow.uturn.backward` becomes `arrow.uturn.forward`.
/// A name with both sides (`arrow.left.and.right…`) is symmetric and stays (Swift `Glyph.directional`).
pub fn directional(name: &str, rtl: bool) -> String {
    if !rtl {
        return name.to_owned();
    }
    let opposite = |p: &str| match p {
        "left" => Some("right"),
        "right" => Some("left"),
        "backward" => Some("forward"),
        "forward" => Some("backward"),
        _ => None,
    };
    let parts: Vec<&str> = name.split('.').collect();
    let mut sides: Vec<&str> = parts.iter().copied().filter(|p| opposite(p).is_some()).collect();
    sides.sort_unstable();
    sides.dedup();
    if sides.len() != 1 {
        return name.to_owned();
    }
    let flipped = parts.iter().map(|p| opposite(p).unwrap_or(p)).collect::<Vec<_>>().join(".");
    if named(&flipped).is_some() { flipped } else { name.to_owned() }
}

/// The glyph `name`, `point_size` points square, tinted `color`. Hidden from assistive technology:
/// the control that holds it carries the label.
pub fn glyph(name: &str, point_size: f32, color: rune::Color) -> El {
    match named(name) {
        Some(i) => icon(i, point_size).color(color).a11y_hidden(),
        None => rune::el().size(point_size, point_size).a11y_hidden(),
    }
}
