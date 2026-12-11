//! Platforms the app doesn't ship on (Linux CI helpers, docs builds): no claim.

pub fn claim_instance(app_id: &str) -> bool {
    let _ = app_id;
    true
}
