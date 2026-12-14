//! A picture opened from the system (Finder's Open With, Explorer's, a `cornermark://open`
//! link): Swift `importFile`. It joins History as an imported capture at the scale its
//! resolution gives, then opens in the editor from there. Headless: a History of its own in a
//! temporary folder, and a fake editor seam.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use cornermark::dispatch::Outcome;
use cornermark::editor::open::{decode, open_file, point_scale};
use cornermark::history::{History, HistoryActions, Services};
use cornermark::settings::{self, SettingsStore};
use cornermark_core::capture_store::{CaptureFilter, CaptureRecord, CaptureStore};
use cornermark_core::document::CaptureKind;
use cornermark_render::Image;

#[derive(Default)]
struct Editor(Mutex<Vec<(CaptureRecord, PathBuf)>>);

struct World {
    history: History,
    editor: Arc<Editor>,
    root: PathBuf,
}

impl Drop for World {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn world(name: &str) -> World {
    cornermark_l10n::set_language_in(cornermark_l10n::Language::En, "en_US");
    let root = std::env::temp_dir().join(format!("cornermark-open-file-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let editor = Arc::new(Editor::default());
    let services = Services {
        clock: Arc::new(|| 1_797_000_000.0),
        local: Arc::new(|_| [2026, 12, 12, 10, 0, 0]),
        copy_png: Arc::new(|_| true),
        copy_file: Arc::new(|_| true),
        actions: HistoryActions {
            edit_picture: {
                let editor = editor.clone();
                Arc::new(move |record: &CaptureRecord, image: &Path| {
                    editor.0.lock().unwrap().push((record.clone(), image.to_path_buf()));
                    Outcome::Done
                })
            },
            ..HistoryActions::unconnected()
        },
    };
    let store = CaptureStore::open(root.join("History")).unwrap();
    World { history: History::new(store, settings::shared(SettingsStore::memory()), services, None, None), editor, root }
}

fn picture(w: u32, h: u32) -> Image {
    let rgba: Vec<u8> = (0..w * h).flat_map(|i| [(i % 251) as u8, (i % 13 * 19) as u8, 90, 255]).collect();
    Image::new(w, h, rgba)
}

#[test]
fn an_opened_picture_joins_history_as_imported_and_opens_in_the_editor() {
    let w = world("png");
    let file = w.root.join("Screenshot.png");
    let image = picture(30, 20);
    // 144 dpi, as a Retina capture is saved: a 2× picture.
    std::fs::write(&file, image.encode_png(Some(144.0))).unwrap();

    assert_eq!(open_file(&w.history, &file), Outcome::Done);

    let records = w.history.store().list(&CaptureFilter::default());
    assert_eq!(records.len(), 1, "the picture is listed");
    let r = &records[0];
    assert_eq!((r.kind, r.pixel_size.width, r.pixel_size.height, r.point_scale), (CaptureKind::Imported, 30.0, 20.0, 2.0));
    let opened = w.editor.0.lock().unwrap();
    assert_eq!(opened.len(), 1, "it opens in the editor");
    assert_eq!(opened[0].0.id, r.id);
    let stored = Image::decode_png(&std::fs::read(&opened[0].1).unwrap()).unwrap();
    assert_eq!(stored.rgba(), image.rgba(), "the editor opens the picture's own pixels");
}

#[test]
fn a_picture_that_cannot_be_read_says_so_and_adds_nothing() {
    let w = world("broken");
    let file = w.root.join("broken.png");
    std::fs::write(&file, b"\x89PNG\r\n\x1a\nnot really").unwrap();
    assert_eq!(open_file(&w.history, &file), Outcome::Done);
    assert!(w.history.store().list(&CaptureFilter::default()).is_empty());
    assert!(w.editor.0.lock().unwrap().is_empty());
    assert_eq!(w.history.last_hud().map(|h| h.message).as_deref(), Some("Could not read the image"));
}

#[test]
fn the_point_scale_follows_the_resolution_as_in_swift() {
    assert_eq!([36.0, 72.0, 96.0, 144.0, 200.0, 216.0, 288.0, 600.0].map(point_scale), [1.0, 1.0, 1.0, 2.0, 3.0, 3.0, 4.0, 4.0]);
    // A JPEG's JFIF density: 144 dots per inch.
    let mut jpeg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new(&mut jpeg).encode(&[200u8; 8 * 8 * 3], 8, 8, image::ExtendedColorType::Rgb8).unwrap();
    jpeg[13] = 1;
    jpeg[14..18].copy_from_slice(&[0, 144, 0, 144]);
    let (image, dpi) = decode(&jpeg).expect("a JPEG");
    assert_eq!((image.width(), image.height(), dpi), (8, 8, 144.0));
}

/// A 2 × 2 uncompressed RGB TIFF at 144 dpi: a type the app does not decode itself.
#[cfg(any(target_os = "macos", windows))]
fn tiff() -> Vec<u8> {
    let pixels: [u8; 12] = [255, 0, 0, 0, 255, 0, 0, 0, 255, 255, 255, 255];
    let entries: [(u16, u16, u32, u32); 12] = [
        (256, 3, 1, 2),
        (257, 3, 1, 2),
        (258, 3, 3, 170),
        (259, 3, 1, 1),
        (262, 3, 1, 2),
        (273, 4, 1, 192),
        (277, 3, 1, 3),
        (278, 3, 1, 2),
        (279, 4, 1, 12),
        (282, 5, 1, 176),
        (283, 5, 1, 184),
        (296, 3, 1, 2),
    ];
    let mut out = b"II*\0".to_vec();
    out.extend_from_slice(&8u32.to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    for (tag, kind, count, value) in entries {
        out.extend_from_slice(&tag.to_le_bytes());
        out.extend_from_slice(&kind.to_le_bytes());
        out.extend_from_slice(&count.to_le_bytes());
        out.extend_from_slice(&value.to_le_bytes());
    }
    out.extend_from_slice(&0u32.to_le_bytes());
    assert_eq!(out.len(), 158);
    out.resize(170, 0);
    for _ in 0..3 {
        out.extend_from_slice(&8u16.to_le_bytes());
    }
    out.resize(176, 0);
    for _ in 0..2 {
        out.extend_from_slice(&144u32.to_le_bytes());
        out.extend_from_slice(&1u32.to_le_bytes());
    }
    out.resize(192, 0);
    out.extend_from_slice(&pixels);
    out
}

#[cfg(any(target_os = "macos", windows))]
#[test]
fn other_types_go_through_the_system_decoder_with_their_resolution() {
    let (image, dpi) = decode(&tiff()).expect("the system reads TIFF");
    assert_eq!((image.width(), image.height(), dpi), (2, 2, 144.0));
    assert_eq!(&image.rgba()[..8], &[255, 0, 0, 255, 0, 255, 0, 255]);
}

#[test]
fn the_open_file_action_sends_a_picture_to_the_editor_and_a_video_to_the_video_editor() {
    let w = world("dispatch");
    let mut features = cornermark::dispatch::ShellFeatures { history: Some(w.history.clone()), ..Default::default() };
    let file = w.root.join("photo.png");
    std::fs::write(&file, picture(8, 6).encode_png(None)).unwrap();
    let open = |f: &mut cornermark::dispatch::ShellFeatures, path: &Path| {
        cornermark::dispatch::perform(&cornermark::url_action::AppAction::OpenFile(path.to_path_buf()), f)
    };
    assert_eq!(open(&mut features, &file), Outcome::Done);
    assert_eq!(w.editor.0.lock().unwrap().len(), 1, "the picture opens in the editor");
    assert_eq!(w.history.store().list(&CaptureFilter::default())[0].point_scale, 1.0, "no resolution: 72 dpi, 1×");

    let video = w.root.join("clip.mov");
    std::fs::write(&video, b"not a movie").unwrap();
    assert_eq!(open(&mut features, &video), Outcome::Unavailable(cornermark::dispatch::Feature::VideoEditor));
    assert_eq!(open(&mut features, &w.root.join("missing.png")), Outcome::Done, "a missing file is logged");
    assert_eq!(w.editor.0.lock().unwrap().len(), 1);
}
