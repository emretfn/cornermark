//! A stepped slider steps one mark whatever Shift says, and in a right-to-left language Left
//! steps up. One test, because the language is process-wide.

use cornermark_design::{Slider, SliderStyle, Theme};
use cornermark_l10n::{self as l10n, Language};
use rune::{Cx, El, Env, Key, KeyEvent, Mods, Runtime, col};

#[derive(Default)]
struct S {
    quality: f64,
    level: f64,
}

fn view(s: &S, cx: &mut Cx<S>) -> El {
    let t = Theme::from_cx(cx);
    col()
        .child(
            Slider::new("Quality", s.quality, 0.0, 2.0)
                .style(SliderStyle::Field)
                .steps(3)
                .build(t, |s: &mut S, v, _| s.quality = v)
                .key("quality"),
        )
        .child(Slider::new("Level", s.level, 0.0, 100.0).build(t, |s: &mut S, v, _| s.level = v).key("level"))
}

fn press(rt: &mut Runtime<S>, key: Key, shift: bool) {
    rt.key(KeyEvent { key, mods: Mods { shift, ..Mods::default() } });
    rt.frame(1.0 / 60.0);
}

#[test]
fn stepped_sliders_ignore_shift_and_right_to_left_turns_left_and_right() {
    let mut rt = Runtime::new(S { quality: 0.0, level: 50.0 }, view, (300.0, 100.0), Env::new(false, 1.0));
    rt.frame(0.0);
    rt.update(|_, tx| tx.focus("quality", true));
    rt.frame(1.0 / 60.0);
    press(&mut rt, Key::Right, true);
    assert_eq!(rt.state.quality, 1.0, "one mark, Shift or not");
    press(&mut rt, Key::End, false);
    assert_eq!(rt.state.quality, 2.0);

    l10n::set_language(Language::Ar);
    rt.update(|_, tx| tx.focus("level", true));
    rt.frame(1.0 / 60.0);
    press(&mut rt, Key::Left, false);
    assert_eq!(rt.state.level, 55.0, "Left steps up right to left");
    press(&mut rt, Key::Right, true);
    assert_eq!(rt.state.level, 30.0);
    l10n::set_language(Language::En);
}
