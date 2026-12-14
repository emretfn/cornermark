//! Every link in F1's `fixtures/golden/url-actions/parses.json` parses as Swift's `URLCommand.parse`
//! did (release scheme, timer at 5 seconds). The action is written back in the fixture's reflection
//! format (`{"case": name, ...}`) and compared as JSON values.

use cornermark::url_action::{
    AppAction, CameraChange, CaptureMode, FullScreen, RecordingControl, RecordingStyle, RecordingTarget, UrlCommandError, parse,
};
use serde_json::{Value, json};

const FIXTURE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../fixtures/golden/url-actions/parses.json");

fn case(name: &str) -> Value {
    json!({ "case": name })
}

fn mode_json(m: &CaptureMode) -> Value {
    match m {
        CaptureMode::Area => case("area"),
        CaptureMode::Window => case("window"),
        CaptureMode::Fullscreen => case("fullscreen"),
        CaptureMode::AllInOne => case("allInOne"),
        CaptureMode::PreviousArea => case("previousArea"),
        CaptureMode::Timed { seconds } => json!({ "case": "timed", "seconds": seconds }),
        CaptureMode::Scrolling => case("scrolling"),
        CaptureMode::Recording => case("recording"),
    }
}

fn style_json(s: RecordingStyle) -> Value {
    case(match s {
        RecordingStyle::Video => "video",
        RecordingStyle::Editing => "editing",
        RecordingStyle::Gif => "gif",
    })
}

fn target_json(t: &RecordingTarget) -> Value {
    match t {
        RecordingTarget::Window(id) => json!({ "case": "window", "value": id }),
        RecordingTarget::Display { display, area } => json!({
            "case": "display",
            "value0": display,
            "area": area.map(|r| json!({ "x": r.origin.x, "y": r.origin.y, "width": r.size.width, "height": r.size.height })),
        }),
    }
}

fn camera_json(c: &CameraChange) -> Value {
    json!({
        "shape": c.shape.map(|s| case(s.raw())),
        "size": c.size.map(|s| case(s.raw())),
        "corner": c.corner.map(|g| case(g.raw())),
        "mirrored": c.mirrored,
        "fullScreen": c.full_screen.map(|f| case(match f { FullScreen::On => "on", FullScreen::Off => "off", FullScreen::Toggle => "toggle" })),
    })
}

fn action_json(a: &AppAction) -> Value {
    match a {
        AppAction::Capture(m) => json!({ "case": "capture", "value": mode_json(m) }),
        AppAction::CaptureOcr => case("captureOCR"),
        AppAction::OpenHistory => case("openHistory"),
        AppAction::OpenSettings => case("openSettings"),
        AppAction::CheckForUpdates => case("checkForUpdates"),
        AppAction::WhatsNew => case("whatsNew"),
        AppAction::RestoreLastOverlay => case("restoreLastOverlay"),
        AppAction::HideOverlays => case("hideOverlays"),
        AppAction::OpenFile(p) => json!({ "case": "openFile", "value": p.to_string_lossy() }),
        AppAction::StartRecording(t, s) => json!({ "case": "startRecording", "value0": target_json(t), "value1": style_json(*s) }),
        AppAction::StopRecording => case("stopRecording"),
        AppAction::ControlRecording(c) => json!({ "case": "controlRecording", "value": case(match c {
            RecordingControl::Pause => "pause",
            RecordingControl::Resume => "resume",
            RecordingControl::Restart => "restart",
            RecordingControl::Discard => "discard",
        }) }),
        AppAction::ChangeCamera(c) => json!({ "case": "changeCamera", "value": camera_json(c) }),
        AppAction::OpenRecordingTestWindow => case("openRecordingTestWindow"),
        AppAction::FilmVideoEditor { folder, scene } => {
            json!({ "case": "filmVideoEditor", "value0": folder.to_string_lossy(), "scene": scene })
        }
        AppAction::OpenRecording(p) => json!({ "case": "openRecording", "value": p.to_string_lossy() }),
        AppAction::ExportRecording(p) => json!({ "case": "exportRecording", "value": p.to_string_lossy() }),
    }
}

fn error_json(e: &UrlCommandError) -> Value {
    match e {
        UrlCommandError::WrongScheme => case("wrongScheme"),
        UrlCommandError::MissingPath => case("missingPath"),
        UrlCommandError::UnknownPath(v) => json!({ "case": "unknownPath", "value": v }),
        UrlCommandError::InvalidFile(v) => json!({ "case": "invalidFile", "value": v }),
        UrlCommandError::InvalidRecording(v) => json!({ "case": "invalidRecording", "value": v }),
        UrlCommandError::InvalidProject(v) => json!({ "case": "invalidProject", "value": v }),
    }
}

fn result_json(r: &Result<AppAction, UrlCommandError>) -> Value {
    match r {
        Ok(a) => json!({ "ok": action_json(a) }),
        Err(e) => json!({ "error": error_json(e) }),
    }
}

fn cases() -> Vec<(String, Value)> {
    let text = std::fs::read_to_string(FIXTURE).unwrap().replace("\r\n", "\n");
    let all: Vec<Value> = serde_json::from_str(&text).unwrap();
    all.into_iter().map(|c| (c["url"].as_str().unwrap().to_owned(), c["result"].clone())).collect()
}

#[test]
fn every_fixture_link_parses_as_swift_did_on_the_release_scheme() {
    let cases = cases();
    assert_eq!(cases.len(), 67);
    let mut wrong = Vec::new();
    for (url, want) in &cases {
        let got = result_json(&parse(url, "cornermark", 5));
        if &got != want {
            wrong.push(format!("{url}\n  want {want}\n  got  {got}"));
        }
    }
    assert!(wrong.is_empty(), "{} of {} links differ:\n{}", wrong.len(), cases.len(), wrong.join("\n"));
}

/// The dev build answers to `cornermark-dev://` the same way, and refuses `cornermark://`.
#[test]
fn the_dev_scheme_parses_the_same_links_the_same_way() {
    for (url, want) in cases() {
        let dev = match url.split_once("://") {
            Some((s, rest)) if s.eq_ignore_ascii_case("cornermark") => format!("cornermark-dev://{rest}"),
            Some(("cornermark-dev", rest)) => format!("cornermark://{rest}"),
            _ => url.clone(),
        };
        assert_eq!(result_json(&parse(&dev, "cornermark-dev", 5)), want, "{dev}");
    }
}

#[test]
fn a_link_without_seconds_takes_the_timer_from_settings() {
    assert_eq!(parse("cornermark://timer", "cornermark", 12), Ok(AppAction::Capture(CaptureMode::Timed { seconds: 12 })));
    assert_eq!(
        parse("cornermark://timer?seconds=3&seconds=9", "cornermark", 12),
        Ok(AppAction::Capture(CaptureMode::Timed { seconds: 3 }))
    );
}

/// Each action-table link without arguments means what its menu item or shortcut means.
#[test]
fn a_table_link_means_what_its_menu_item_does() {
    use cornermark::actions::{ActionId, specs};
    for spec in specs() {
        let Some(path) = spec.url_path else {
            assert_eq!(spec.id, ActionId::Quit, "only Quit has no link");
            continue;
        };
        if let Some(action) = AppAction::make(spec.id, 5) {
            assert_eq!(parse(&format!("cornermark://{path}"), "cornermark", 5), Ok(action), "{path}");
        } else {
            assert!(matches!(spec.id, ActionId::OpenFile | ActionId::Record | ActionId::EditRecording), "{path}");
        }
    }
}
