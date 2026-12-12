//! The binary property list reader against the preferences file cfprefsd wrote for the Swift
//! app's stores (fixtures/golden/migration).

use cornermark_core::plist::{self, Value};

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../fixtures/golden/migration");

fn expected() -> serde_json::Value {
    serde_json::from_str(&std::fs::read_to_string(format!("{ROOT}/expected.json")).unwrap()).unwrap()
}

#[test]
fn reads_the_swift_apps_preferences_file() {
    let bytes = std::fs::read(format!("{ROOT}/local.emretufan.cornermark.plist")).unwrap();
    let top = plist::parse(&bytes).expect("a binary plist");
    let expected = expected();
    let data = |key: &str| match top.get(key) {
        Some(Value::Data(d)) => String::from_utf8(d.clone()).unwrap(),
        other => panic!("{key}: {other:?}"),
    };
    assert_eq!(data("cornermark.settings"), expected["settings"].as_str().unwrap());
    for key in ["cornermark.palette.favorites", "cornermark.presets.style", "cornermark.presets.background"] {
        assert_eq!(data(key), expected["editor"][key].as_str().unwrap(), "{key}");
    }
    assert_eq!(top.get("cornermark.inputMonitoringAsked"), Some(&Value::Bool(true)));
    assert_eq!(top.get("missing"), None);
}

/// A plist with every object kind a preferences file can hold, written by hand from the format
/// (Apple's CFBinaryPList.c): `{"a": [1, -7, 3.5, "é", <date 5>], "b": false, "c": "x"}`.
#[test]
fn reads_every_value_kind() {
    let mut objects: Vec<Vec<u8>> = vec![
        vec![0xD3, 1, 2, 3, 4, 5, 6],                               // 0: dict, 3 pairs (keys 1..3, values 4..6)
        vec![0x51, b'a'],                                           // 1
        vec![0x51, b'b'],                                           // 2
        vec![0x51, b'c'],                                           // 3
        vec![0xA5, 7, 8, 9, 10, 11],                                // 4: array
        vec![0x08],                                                 // 5: false
        vec![0x51, b'x'],                                           // 6
        vec![0x10, 1],                                              // 7: 1
        vec![0x13, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xF9], // 8: -7
        [vec![0x23], 3.5f64.to_be_bytes().to_vec()].concat(),       // 9
        vec![0x61, 0x00, 0xE9],                                     // 10: utf-16 "é"
        [vec![0x33], 5f64.to_be_bytes().to_vec()].concat(),         // 11: date
    ];
    let mut bytes = b"bplist00".to_vec();
    let mut offsets = vec![];
    for o in objects.drain(..) {
        offsets.push(bytes.len() as u8);
        bytes.extend(o);
    }
    let table = bytes.len() as u64;
    bytes.extend(&offsets);
    bytes.extend([0, 0, 0, 0, 0, 0, 1, 1]);
    bytes.extend((offsets.len() as u64).to_be_bytes());
    bytes.extend(0u64.to_be_bytes());
    bytes.extend(table.to_be_bytes());
    let top = plist::parse(&bytes).unwrap();
    assert_eq!(
        top.get("a"),
        Some(&Value::Array(vec![Value::Int(1), Value::Int(-7), Value::Real(3.5), Value::String("é".into()), Value::Date(5.0)]))
    );
    assert_eq!(top.get("b"), Some(&Value::Bool(false)));
    assert_eq!(top.get("c"), Some(&Value::String("x".into())));
}

#[test]
fn refuses_what_is_not_a_binary_plist() {
    assert!(plist::parse(b"").is_none());
    assert!(plist::parse(b"<?xml version=\"1.0\"?><plist/>").is_none());
    assert!(plist::parse(b"bplist00garbage").is_none());
    // An object that refers to itself must not loop forever.
    let mut bytes = b"bplist00".to_vec();
    bytes.extend([0xA1, 0]);
    bytes.push(8);
    bytes.extend([0, 0, 0, 0, 0, 0, 1, 1]);
    bytes.extend(1u64.to_be_bytes());
    bytes.extend(0u64.to_be_bytes());
    bytes.extend(10u64.to_be_bytes());
    assert!(plist::parse(&bytes).is_none());
}
