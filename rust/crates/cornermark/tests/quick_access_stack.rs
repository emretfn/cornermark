//! The card stack's lifecycle on an injected clock, ported from Swift's `checkOverlayLifecycle`
//! (HarnessShell `ChecksOverlay.swift`), and the swipe's arithmetic from its swipe section.

use cornermark::quick_access::model::{CardState, RECENT_LIMIT, Stack, Swipe, SwipeStep, thumbnail};
use cornermark_capture::Bitmap;

const WHEN: [i32; 6] = [2026, 11, 3, 14, 5, 9];

fn add(stack: &mut Stack, auto_close: Option<f64>, now: f64) -> u64 {
    let image = Bitmap::filled(640, 400, [50, 128, 180, 255]);
    let thumb = thumbnail(&image, 640);
    stack.add(image, thumb, 1.0, WHEN, auto_close, now)
}

fn state(stack: &Stack, id: u64) -> Option<(CardState, Option<f64>)> {
    stack.card(id).map(|c| (c.state, c.remaining))
}

#[test]
fn a_card_counts_down_only_while_idle_and_can_be_restored() {
    let mut s = Stack::default();
    let t0 = 1000.0;
    let card = add(&mut s, Some(8.0), t0);
    assert_eq!(state(&s, card), Some((CardState::Visible, Some(8.0))), "new card gets the configured auto-close delay");

    s.tick(t0 + 5.0);
    assert_eq!(state(&s, card), Some((CardState::Visible, Some(3.0))), "5 s idle: 3 s left, still open");

    s.set_hovering(card, true);
    s.tick(t0 + 105.0);
    assert_eq!(state(&s, card), Some((CardState::Hovering, Some(3.0))), "100 s of hovering: the countdown is paused");
    s.set_hovering(card, false);
    s.tick(t0 + 107.0);
    assert_eq!(state(&s, card), Some((CardState::Visible, Some(1.0))), "after the pointer leaves, it resumes where it stopped");
    assert_eq!(s.tick(t0 + 109.0), vec![card], "the countdown reaching zero closes the card");
    assert!(s.cards().is_empty());
    assert_eq!(s.recently_closed().last().map(|c| (c.id, c.state)), Some((card, CardState::Closing)), "kept for restore");

    assert_eq!(s.restore_last(Some(8.0), t0 + 110.0), Some(card));
    assert_eq!(state(&s, card), Some((CardState::Visible, Some(8.0))), "restore brings it back visible with a fresh delay");
    assert_eq!(s.restore_last(Some(8.0), t0 + 110.0), None, "nothing else closed");
    assert_eq!(s.cards().len(), 1);

    s.tick(t0 + 1000.0);
    assert!(s.cards().is_empty(), "a long idle gap closes the card on the next tick");
    s.restore_last(Some(8.0), t0 + 1000.0);
    s.close_all();

    let never = add(&mut s, None, t0);
    s.tick(t0 + 100_000.0);
    assert_eq!(state(&s, never), Some((CardState::Visible, None)), "auto-close Never: the card survives any idle time");
}

#[test]
fn hide_all_drag_and_stack_order() {
    let mut s = Stack::default();
    let t0 = 0.0;
    let a = add(&mut s, Some(8.0), t0);
    let b = add(&mut s, Some(8.0), t0);
    let c = add(&mut s, Some(8.0), t0);
    assert_eq!(s.cards().iter().map(|c| c.id).collect::<Vec<_>>(), vec![c, b, a], "newest first");

    s.toggle_hidden(t0);
    assert!(s.is_hidden());
    s.tick(t0 + 500.0);
    assert_eq!(s.cards().len(), 3, "hidden cards do not count down");
    s.toggle_hidden(t0 + 500.0);
    assert!(!s.is_hidden());
    s.toggle_hidden(t0 + 500.0);
    let d = add(&mut s, Some(8.0), t0 + 500.0);
    assert!(!s.is_hidden() && s.cards().len() == 4, "a new capture shows hidden cards again");

    s.begin_drag(d);
    assert_eq!(state(&s, d).unwrap().0, CardState::Dragging);
    s.tick(t0 + 505.0);
    assert_eq!(state(&s, d).unwrap().1, Some(8.0), "dragging pauses the countdown");
    assert!(!s.end_drag(d, false), "a drop on nothing keeps the card");
    assert_eq!(state(&s, d).unwrap().0, CardState::Visible);
    s.begin_drag(d);
    assert!(s.end_drag(d, true), "a drop into an app closes the card");
    assert!(s.card(d).is_none());

    s.close(b);
    assert_eq!(s.cards().iter().map(|c| c.id).collect::<Vec<_>>(), vec![c, a], "closing a middle card closes the gap");

    s.settings_changed(Some(15.0));
    assert!(s.cards().iter().all(|c| c.remaining == Some(15.0)), "a new auto-close delay restarts every counting card");
}

#[test]
fn only_the_last_ten_closed_cards_can_come_back() {
    let mut s = Stack::default();
    let ids: Vec<u64> = (0..12).map(|_| add(&mut s, Some(8.0), 0.0)).collect();
    s.close_all();
    assert_eq!(s.recently_closed().len(), RECENT_LIMIT);
    let mut back = Vec::new();
    while let Some(id) = s.restore_last(None, 0.0) {
        back.push(id);
    }
    assert_eq!(back.len(), RECENT_LIMIT);
    // Closing all closes the newest first, so the two newest closed first and dropped out.
    assert!(!back.contains(&ids[11]) && !back.contains(&ids[10]), "the first two closed are gone: {back:?}");
    assert_eq!(back[0], ids[0], "the last one closed comes back first");
}

#[test]
fn a_swipe_toward_the_edge_slides_and_dismisses_and_a_short_one_springs_back() {
    let width = 220.0;
    let mut sw = Swipe::default();
    assert_eq!(
        sw.step(30.0, 2.0, false, width, 1.0),
        SwipeStep::Moved { dx: 30.0, alpha: 1.0 - 30.0 / (width * 1.4) },
        "drags the card along"
    );
    assert_eq!(sw.step(0.0, 0.0, true, width, 1.0), SwipeStep::SpringBack, "a short swipe springs back");
    assert!(!sw.is_active());

    sw.step(40.0, 1.0, false, width, 1.0);
    assert_eq!(sw.step(120.0, 0.0, true, width, 1.0), SwipeStep::Dismiss, "a long swipe toward the edge dismisses");

    assert_eq!(sw.step(4.0, 60.0, false, width, 1.0), SwipeStep::Ignored, "vertical scrolling does not start a swipe");
    assert!(!sw.is_active());
    sw.step(-200.0, 0.0, false, width, 1.0);
    assert_eq!(sw.step(0.0, 0.0, true, width, 1.0), SwipeStep::SpringBack, "a swipe away from the edge never dismisses");

    // A left-hand corner dismisses toward the left.
    sw.step(-100.0, 0.0, false, width, -1.0);
    assert_eq!(sw.step(0.0, 0.0, false, width, -1.0), SwipeStep::Moved { dx: -100.0, alpha: 1.0 - 100.0 / (width * 1.4) });
    assert_eq!(sw.step(-10.0, 0.0, true, width, -1.0), SwipeStep::Dismiss);
    // The card never fades below 20%.
    sw.step(1000.0, 0.0, false, width, 1.0);
    assert_eq!(sw.step(0.0, 0.0, false, width, 1.0), SwipeStep::Moved { dx: 1000.0, alpha: 0.2 });
}

/// The swipe follows the fingers whichever way the system scrolls (Swift reads
/// `isDirectionInvertedFromDevice`): with natural scrolling off, content travels against them.
#[test]
fn a_swipe_follows_the_fingers_with_natural_scrolling_on_or_off() {
    use cornermark::quick_access::model::finger_travel;
    assert_eq!(finger_travel(12.0, true), 12.0);
    assert_eq!(finger_travel(12.0, false), -12.0);
    assert_eq!(finger_travel(-5.0, false), 5.0);
}

/// A closing card slides toward its screen edge by its width and the 16pt margin while it fades
/// (Swift `dismiss`): eased out, so most of the travel comes first.
#[test]
fn a_closing_card_slides_off_toward_its_edge() {
    use cornermark::quick_access::model::layout::slid_out;
    use cornermark::settings::ScreenCorner;
    let rect = [1204.0, 664.0, 220.0, 150.0];
    assert_eq!(slid_out(rect, ScreenCorner::BottomRight, 0.0), rect);
    assert_eq!(slid_out(rect, ScreenCorner::BottomRight, 1.0), [1440.0, 664.0, 220.0, 150.0], "past the right edge");
    assert_eq!(slid_out([16.0, 41.0, 160.0, 109.0], ScreenCorner::TopLeft, 1.0), [-160.0, 41.0, 160.0, 109.0], "past the left edge");
    let half = slid_out(rect, ScreenCorner::TopRight, 0.5);
    assert!(half[0] > 1204.0 + 118.0 && half[0] < 1440.0, "ease-out: past halfway at half time, {half:?}");
}
