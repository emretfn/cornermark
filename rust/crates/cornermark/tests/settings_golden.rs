//! The settings JSON against the Swift app's (fixtures/golden/settings): the same stored value,
//! read the same way, so the migration (M1) copies it across unchanged.

use cornermark::settings::Settings;
use serde_json::Value;

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../fixtures/golden/settings");

fn fixture(name: &str) -> Value {
    serde_json::from_str(&std::fs::read_to_string(format!("{ROOT}/{name}")).expect("fixture")).expect("json")
}

/// Equal as JSON values, numbers by value (Swift writes `8`, a float may come back as `8.0`).
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(x, y)| same(x, y)),
        (Value::Object(x), Value::Object(y)) => x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| same(v, w))),
        _ => a == b,
    }
}

fn stored(v: &Value) -> Value {
    serde_json::from_str(v["stored"].as_str().expect("stored string")).expect("stored json")
}

#[test]
fn a_fresh_install_stores_what_swift_stores() {
    let ours: Value = serde_json::from_str(&Settings::default().to_json()).unwrap();
    let swift = stored(&fixture("defaults.json"));
    assert!(same(&ours, &swift), "ours:  {ours}\nswift: {swift}");
}

#[test]
fn every_stored_value_reads_back_as_swift_reads_it() {
    let Value::Array(reads) = fixture("reads.json") else { panic!("reads.json is a list") };
    assert!(reads.len() >= 30);
    for case in &reads {
        let input = case["input"].as_str().unwrap();
        let ours: Value = serde_json::from_str(&Settings::from_json(input).to_json()).unwrap();
        let swift = stored(case);
        assert!(same(&ours, &swift), "input {input}\nours:  {ours}\nswift: {swift}");
    }
}

#[test]
fn what_rust_writes_reads_back_unchanged() {
    let Value::Array(reads) = fixture("reads.json") else { panic!() };
    for case in &reads {
        let once = Settings::from_json(case["input"].as_str().unwrap());
        assert_eq!(Settings::from_json(&once.to_json()), once);
    }
}

#[test]
fn an_unreadable_value_is_the_defaults() {
    assert_eq!(Settings::from_json("not json"), Settings::default());
    assert_eq!(Settings::from_json("[1, 2]"), Settings::default());
}
