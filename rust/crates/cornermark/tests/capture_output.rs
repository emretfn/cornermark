//! What happens to a capture once it is taken (Swift `AppCoordinator.handleCaptured` and
//! `ImageOutput`): copied, saved, a sound, and the HUD's confirmation, by the settings.

use std::path::PathBuf;
use std::sync::Mutex;

use cornermark::capture::output::{self, Hud, Outputs};
use cornermark::settings::{AfterCapture, SaveFormat, Settings};
use cornermark_capture::Bitmap;

#[derive(Default)]
struct Fake {
    copied: Mutex<Vec<Vec<u8>>>,
    sounds: Mutex<u32>,
    folder: PathBuf,
}

impl Outputs for Fake {
    fn copy_png(&self, png: &[u8]) -> bool {
        self.copied.lock().unwrap().push(png.to_vec());
        true
    }
    fn play_sound(&self) {
        *self.sounds.lock().unwrap() += 1;
    }
    fn now(&self) -> [i32; 6] {
        [2026, 11, 3, 14, 5, 9]
    }
    fn default_save_folder(&self) -> PathBuf {
        self.folder.clone()
    }
}

fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("cornermark-output-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn picture() -> Bitmap {
    let mut px = Vec::new();
    for i in 0..6u8 {
        px.extend_from_slice(&[i * 40, 255 - i * 40, 7, 255]);
    }
    Bitmap::new(3, 2, px)
}

fn after(flags: &[AfterCapture]) -> Settings {
    Settings { after_capture: AfterCapture(flags.iter().map(|f| f.0).sum()), ..Settings::default() }
}

#[test]
fn by_default_the_capture_is_copied_as_png_with_a_sound_and_the_card_confirms_it() {
    let dir = temp("default");
    let fake = Fake { folder: dir.clone(), ..Fake::default() };
    let done = output::deliver(&picture(), &Settings::default(), &fake);
    let copied = fake.copied.lock().unwrap();
    assert_eq!(copied.len(), 1);
    assert_eq!(Bitmap::decode_png(&copied[0]).unwrap(), picture());
    assert_eq!(*fake.sounds.lock().unwrap(), 1);
    assert_eq!(done.saved, None);
    // The Quick Access card shows instead of a HUD (C2).
    assert_eq!(done.hud, None);
    assert!(done.show_card);
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0, "nothing saved");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn without_the_card_a_copy_says_copied_and_no_sound_plays_when_switched_off() {
    let fake = Fake::default();
    let mut s = after(&[AfterCapture::COPY]);
    s.play_sound = false;
    let done = output::deliver(&picture(), &s, &fake);
    assert_eq!(done.hud, Some(Hud::done("Copied to clipboard")));
    assert_eq!(*fake.sounds.lock().unwrap(), 0);
}

#[test]
fn a_saved_capture_is_named_for_its_time_never_overwrites_and_says_where_it_went() {
    let dir = temp("save");
    let fake = Fake { folder: dir.join("Desktop"), ..Fake::default() };
    let s = after(&[AfterCapture::SAVE, AfterCapture::COPY]);
    let first = output::deliver(&picture(), &s, &fake);
    let second = output::deliver(&picture(), &s, &fake);
    let name = "Cornermark 2026-11-03 at 14.05.09.png";
    assert_eq!(first.saved, Some(dir.join("Desktop").join(name)));
    assert_eq!(second.saved, Some(dir.join("Desktop").join("Cornermark 2026-11-03 at 14.05.09 2.png")));
    // Saving comes after copying, so its confirmation is the one shown.
    assert_eq!(first.hud, Some(Hud::done(&format!("Saved {name}"))));
    let saved = std::fs::read(first.saved.unwrap()).unwrap();
    assert_eq!(Bitmap::decode_png(&saved).unwrap(), picture());
    assert_eq!(fake.copied.lock().unwrap().len(), 2);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn the_chosen_folder_and_jpeg_format_are_used_and_the_card_keeps_the_hud_quiet() {
    let dir = temp("jpeg");
    let fake = Fake { folder: dir.join("unused"), ..Fake::default() };
    let mut s = after(&[AfterCapture::SAVE, AfterCapture::SHOW_OVERLAY]);
    s.save_folder = Some(dir.join("Shots").display().to_string());
    s.image_format = SaveFormat::Jpeg;
    let done = output::deliver(&picture(), &s, &fake);
    let path = done.saved.unwrap();
    assert_eq!(path, dir.join("Shots").join("Cornermark 2026-11-03 at 14.05.09.jpg"));
    assert_eq!(&std::fs::read(&path).unwrap()[..3], &[0xFF, 0xD8, 0xFF], "a JPEG file");
    assert_eq!(done.hud, None);
    assert!(fake.copied.lock().unwrap().is_empty());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_folder_that_cannot_be_written_says_could_not_save_even_with_the_card() {
    let dir = temp("blocked");
    std::fs::write(dir.join("file"), b"x").unwrap();
    let fake = Fake::default();
    let mut s = after(&[AfterCapture::SAVE, AfterCapture::SHOW_OVERLAY]);
    s.save_folder = Some(dir.join("file").display().to_string());
    let done = output::deliver(&picture(), &s, &fake);
    assert_eq!(done.saved, None);
    assert_eq!(done.hud, Some(Hud::warning("Could not save")));
    std::fs::remove_dir_all(dir).unwrap();
}
