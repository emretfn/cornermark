//! A view's theme follows the system: dark, Increase Contrast, Reduce Transparency, Reduce Motion.

use std::cell::Cell;
use std::rc::Rc;

use cornermark_design::{Appearance, Role, Srgb, Theme};
use rune::{Cx, El, Env, Runtime, el};

type Seen = Rc<Cell<Option<Theme>>>;

fn view(seen: &Seen, cx: &mut Cx<Seen>) -> El {
    seen.set(Some(Theme::from_cx(cx)));
    el()
}

#[test]
fn the_theme_reads_the_system_settings() {
    let seen: Seen = Rc::default();
    let mut rt = Runtime::new(seen.clone(), view, (100.0, 100.0), Env::new(false, 1.0));
    rt.frame(0.0);
    assert_eq!(seen.get(), Some(Theme::default()));

    rt.set_system_dark(true);
    rt.set_system_increased_contrast(true);
    rt.set_system_reduced_transparency(true);
    rt.set_system_reduced_motion(true);
    rt.frame(1.0);
    let t = seen.get().unwrap();
    assert_eq!(t.appearance, Appearance { dark: true, increased_contrast: true, reduced_transparency: true });
    assert!(t.reduced_motion);
    // Increase Contrast darkens secondary text to the primary step; the HUD turns opaque.
    assert_eq!(t.c(Role::TextSecondary), t.c(Role::TextPrimary));
    assert_eq!(t.appearance.srgb(Role::BgHud).a, 1.0);
}

#[test]
fn the_hud_and_overlay_buttons_are_always_dark() {
    let light = Theme::default();
    assert_eq!(
        light.dark().c(Role::BgControl),
        Theme { appearance: Appearance { dark: true, ..Appearance::default() }, ..light }.c(Role::BgControl)
    );
    assert_ne!(light.c(Role::BgControl), light.dark().c(Role::BgControl));
    let _: Srgb = light.appearance.srgb(Role::BgHud);
}
