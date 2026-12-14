//! What the update check and What's New read from GitHub's release feed (Swift `Update.swift`:
//! `AppVersion`, `AppRelease`, `ReleaseNotes`, `ReleaseEntry`; `WhatsNewWindow.swift`:
//! `WhatsNewContent`). Pure: the HTTP request, the translated section titles and the texts made
//! from the notes are the shell's.

use std::fmt;
use std::sync::OnceLock;

use regex::Regex;
use serde_json::{Map, Value};

/// A release number such as `0.2.1`. Anything other than three numeric parts is not a version.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AppVersion {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
}

impl AppVersion {
    pub const fn new(major: u64, minor: u64, patch: u64) -> AppVersion {
        AppVersion { major, minor, patch }
    }

    /// Accepts `0.2.1` and `v0.2.1`: three parts of ASCII digits that fit Swift's `Int`.
    pub fn parse(text: &str) -> Option<AppVersion> {
        let body = text.strip_prefix('v').unwrap_or(text);
        let parts: Vec<&str> = body.split('.').collect();
        if parts.len() != 3 {
            return None;
        }
        let number = |p: &str| -> Option<u64> {
            if p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            p.parse::<i64>().ok().map(|n| n as u64)
        };
        Some(AppVersion::new(number(parts[0])?, number(parts[1])?, number(parts[2])?))
    }
}

impl fmt::Display for AppVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

/// GitHub's answer could not be read as a release (Swift `UpdateError.badResponse`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BadResponse;

/// What the latest-release feed says, already checked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppRelease {
    pub version: AppVersion,
    /// The release body, markdown as published.
    pub notes: String,
    pub page_url: String,
    /// None while the release exists but its DMG has not been uploaded yet.
    pub dmg_url: Option<String>,
}

impl AppRelease {
    /// The asset the Swift updater installs; a release without it is not offered.
    pub const ASSET_NAME: &'static str = "Cornermark.dmg";

    /// The only URLs the updater follows or opens: https, and with `allow_local` (debug builds,
    /// for end-to-end runs against a local server) `http://127.0.0.1`.
    pub fn is_trusted(url: &str, allow_local: bool) -> bool {
        let Some((scheme, host)) = scheme_and_host(url) else { return false };
        match scheme.to_ascii_lowercase().as_str() {
            "https" => true,
            "http" => allow_local && host == "127.0.0.1",
            _ => false,
        }
    }

    /// Reads `GET /repos/{owner}/{repo}/releases/latest`.
    pub fn parse(json: &[u8], allow_local: bool) -> Result<AppRelease, BadResponse> {
        let value: Value = serde_json::from_slice(json).map_err(|_| BadResponse)?;
        let o = value.as_object().ok_or(BadResponse)?;
        let tag = string(o, "tag_name")?;
        let body = string(o, "body")?;
        let page = string(o, "html_url")?;
        let assets = match o.get("assets") {
            None | Some(Value::Null) => Vec::new(),
            Some(Value::Array(a)) => a
                .iter()
                .map(|a| {
                    let a = a.as_object().ok_or(BadResponse)?;
                    Ok((string(a, "name")?, string(a, "browser_download_url")?))
                })
                .collect::<Result<Vec<_>, _>>()?,
            Some(_) => return Err(BadResponse),
        };
        let version = tag.as_deref().and_then(AppVersion::parse).ok_or(BadResponse)?;
        let page = page.filter(|p| AppRelease::is_trusted(p, allow_local)).ok_or(BadResponse)?;
        let dmg = assets
            .into_iter()
            .find(|(name, _)| name.as_deref() == Some(Self::ASSET_NAME))
            .and_then(|(_, url)| url)
            .filter(|url| AppRelease::is_trusted(url, allow_local));
        Ok(AppRelease { version, notes: body.unwrap_or_default(), page_url: page, dmg_url: dmg })
    }
}

/// An optional string field as Swift's `Decodable` reads it: missing or null is none, any other
/// type fails the whole answer.
fn string(o: &Map<String, Value>, key: &str) -> Result<Option<String>, BadResponse> {
    match o.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        Some(_) => Err(BadResponse),
    }
}

fn boolean(o: &Map<String, Value>, key: &str) -> Result<Option<bool>, BadResponse> {
    match o.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(b)) => Ok(Some(*b)),
        Some(_) => Err(BadResponse),
    }
}

/// The scheme and host of an absolute URL as Foundation's `URL(string:)` splits it; none for
/// text that is not a URL or has no host.
fn scheme_and_host(url: &str) -> Option<(&str, &str)> {
    if url.is_empty() || url.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return None;
    }
    let (scheme, rest) = url.split_once(':')?;
    let mut chars = scheme.chars();
    if !chars.next().is_some_and(|c| c.is_ascii_alphabetic()) || !chars.all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c)) {
        return None;
    }
    let authority = rest.strip_prefix("//")?;
    let authority = &authority[..authority.find(['/', '?', '#']).unwrap_or(authority.len())];
    let host_port = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
    let host = if host_port.starts_with('[') {
        &host_port[..host_port.find(']').map_or(host_port.len(), |i| i + 1)]
    } else {
        host_port.split(':').next().unwrap_or("")
    };
    (!host.is_empty()).then_some((scheme, host))
}

/// One heading of the notes and its bullets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Section {
    /// Empty for bullets that come before any heading. "New" and "Fixed" are the app's own names
    /// for the changelog's groups (the shell translates them); any other title is the release's.
    pub title: String,
    pub items: Vec<String>,
}

/// The notes of one release as people read them: the markdown of a GitHub release body with its
/// links, scopes and markup removed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReleaseNotes {
    pub sections: Vec<Section>,
}

fn regex(cell: &'static OnceLock<Regex>, pattern: &str) -> &'static Regex {
    cell.get_or_init(|| Regex::new(pattern).expect("a valid pattern"))
}

static LINK: OnceLock<Regex> = OnceLock::new();
static SCOPE: OnceLock<Regex> = OnceLock::new();
static TRAILING_LINKS: OnceLock<Regex> = OnceLock::new();
static VERSION_HEADING: OnceLock<Regex> = OnceLock::new();

/// Swift's `CharacterSet.whitespaces`: tab and the space separators, not line breaks.
fn is_space(c: char) -> bool {
    matches!(c, '\t' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'..='\u{200a}' | '\u{202f}' | '\u{205f}' | '\u{3000}')
}

fn trim(s: &str) -> &str {
    s.trim_matches(is_space)
}

/// Splits at every line break, `\r\n` counting as one (Swift splits on `Character.isNewline`).
fn lines(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut it = text.char_indices().peekable();
    while let Some((i, c)) = it.next() {
        if matches!(c, '\n' | '\r' | '\u{0b}' | '\u{0c}' | '\u{85}' | '\u{2028}' | '\u{2029}') {
            out.push(&text[start..i]);
            let mut end = i + c.len_utf8();
            if c == '\r'
                && let Some(&(j, '\n')) = it.peek()
            {
                it.next();
                end = j + 1;
            }
            start = end;
        }
    }
    out.push(&text[start..]);
    out
}

impl ReleaseNotes {
    /// Release-please titles for the section names that predate the changelog-sections setting.
    fn renamed(title: &str) -> &str {
        match title {
            "Features" => "New",
            "Bug Fixes" => "Fixed",
            other => other,
        }
    }

    pub fn parse(markdown: &str) -> ReleaseNotes {
        let mut sections: Vec<Section> = Vec::new();
        let mut paragraphs: Vec<String> = Vec::new();
        let mut paragraph: Vec<&str> = Vec::new();
        let mut saw_bullet = false;
        let mut current: Option<usize> = None;

        fn end_paragraph(paragraph: &mut Vec<&str>, paragraphs: &mut Vec<String>) {
            if !paragraph.is_empty() {
                paragraphs.push(paragraph.join(" "));
            }
            paragraph.clear();
        }
        fn section(sections: &mut Vec<Section>, title: &str) -> usize {
            if let Some(i) = sections.iter().position(|s| s.title == title) {
                return i;
            }
            sections.push(Section { title: title.to_owned(), items: Vec::new() });
            sections.len() - 1
        }

        for raw in lines(markdown) {
            let line = trim(raw);
            if line.is_empty() {
                end_paragraph(&mut paragraph, &mut paragraphs);
                continue;
            }
            if let Some(heading) = Self::heading(line) {
                end_paragraph(&mut paragraph, &mut paragraphs);
                if Self::is_version_heading(heading) {
                    continue;
                }
                let title = Self::plain(heading);
                current = Some(section(&mut sections, Self::renamed(&title)));
            } else if let Some(rest) = line.strip_prefix("* ").or_else(|| line.strip_prefix("- ")) {
                end_paragraph(&mut paragraph, &mut paragraphs);
                saw_bullet = true;
                let item = Self::item(rest);
                let index = current.unwrap_or_else(|| section(&mut sections, ""));
                current = Some(index);
                if !item.is_empty() {
                    sections[index].items.push(item);
                }
            } else {
                paragraph.push(line);
            }
        }
        end_paragraph(&mut paragraph, &mut paragraphs);

        if !saw_bullet {
            let items = paragraphs.iter().map(|p| Self::item(p)).filter(|i| !i.is_empty()).collect();
            sections = vec![Section { title: String::new(), items }];
        }
        sections.retain(|s| !s.items.is_empty());
        ReleaseNotes { sections }
    }

    fn heading(line: &str) -> Option<&str> {
        let marks = line.chars().take_while(|&c| c == '#').count();
        if !(1..=6).contains(&marks) || !line[marks..].starts_with(' ') {
            return None;
        }
        Some(line[marks..].trim_matches(['#', ' ']))
    }

    /// `[0.2.1](compare-url) (2026-11-03)`, the line release-please puts above every release.
    fn is_version_heading(heading: &str) -> bool {
        regex(&VERSION_HEADING, r"^\[?v?\d+\.\d+").is_match(heading)
    }

    fn plain(text: &str) -> String {
        let linked = regex(&LINK, r"\[([^\]]*)\]\([^)]*\)").replace_all(text, "$1");
        trim(&linked.replace("**", "")).to_owned()
    }

    /// Drops the `**scope:** ` lead and the trailing issue and commit links, which mean nothing to
    /// a reader, then raises the first letter.
    fn item(markdown: &str) -> String {
        let scoped = regex(&SCOPE, r"^\*\*[^*]+:\*\*\s*").replace(markdown, "");
        let bare = regex(&TRAILING_LINKS, r"(\s*\(\[(#[0-9]+|[0-9a-f]{7,40})\]\([^)]*\)\))+\s*$").replace(&scoped, "");
        let text = Self::plain(&bare);
        let mut chars = text.chars();
        match chars.next() {
            Some(first) => first.to_uppercase().chain(chars).collect(),
            None => text,
        }
    }
}

/// One published release in the history list.
#[derive(Clone, Debug, PartialEq)]
pub struct ReleaseEntry {
    pub version: AppVersion,
    /// Seconds since 1970; none when GitHub gave no readable date.
    pub published_at: Option<f64>,
    pub notes: ReleaseNotes,
}

impl ReleaseEntry {
    /// Reads `GET /repos/{owner}/{repo}/releases`, newest version first. Drafts, pre-releases and
    /// tags that are not versions are skipped.
    pub fn parse_list(json: &[u8]) -> Result<Vec<ReleaseEntry>, BadResponse> {
        let value: Value = serde_json::from_slice(json).map_err(|_| BadResponse)?;
        let list = value.as_array().ok_or(BadResponse)?;
        let mut entries = Vec::new();
        for item in list {
            let o = item.as_object().ok_or(BadResponse)?;
            let tag = string(o, "tag_name")?;
            let body = string(o, "body")?;
            let published = string(o, "published_at")?;
            let draft = boolean(o, "draft")?;
            let prerelease = boolean(o, "prerelease")?;
            if draft == Some(true) || prerelease == Some(true) {
                continue;
            }
            let Some(version) = tag.as_deref().and_then(AppVersion::parse) else { continue };
            entries.push(ReleaseEntry {
                version,
                published_at: published.as_deref().and_then(parse_iso8601),
                notes: ReleaseNotes::parse(body.as_deref().unwrap_or("")),
            });
        }
        // Stable, like Swift's sort, so equal versions keep GitHub's order.
        entries.sort_by_key(|e| std::cmp::Reverse(e.version));
        Ok(entries)
    }
}

/// `2026-11-03T10:15:00Z` or `…+02:00` (Foundation's `ISO8601DateFormatter` with its default
/// options: no fractional seconds). A day past the month's end rolls over, as Foundation does.
pub fn parse_iso8601(text: &str) -> Option<f64> {
    let b = text.as_bytes();
    let num = |r: std::ops::Range<usize>| -> Option<i64> {
        let s = text.get(r)?;
        (!s.is_empty() && s.bytes().all(|c| c.is_ascii_digit())).then(|| s.parse().ok()).flatten()
    };
    if b.len() < 20 || b[4] != b'-' || b[7] != b'-' || b[10] != b'T' || b[13] != b':' || b[16] != b':' {
        return None;
    }
    let (year, month, day) = (num(0..4)?, num(5..7)?, num(8..10)?);
    let (hour, minute, second) = (num(11..13)?, num(14..16)?, num(17..19)?);
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) || hour > 23 || minute > 59 || second > 59 {
        return None;
    }
    let zone = &text[19..];
    let offset = match zone {
        "Z" => 0,
        _ => {
            let sign = match zone.as_bytes()[0] {
                b'+' => 1,
                b'-' => -1,
                _ => return None,
            };
            let digits = zone[1..].replace(':', "");
            if digits.len() != 4 || !digits.bytes().all(|c| c.is_ascii_digit()) {
                return None;
            }
            let (h, m): (i64, i64) = (digits[..2].parse().ok()?, digits[2..].parse().ok()?);
            sign * (h * 3600 + m * 60)
        }
    };
    let days = days_from_civil(year, month, 1) + day - 1;
    Some((days * 86_400 + hour * 3600 + minute * 60 + second - offset) as f64)
}

/// Days since 1970-01-01 of a proleptic Gregorian date (Howard Hinnant's algorithm).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// What the What's New window shows. `Loaded` is never empty.
#[derive(Clone, Debug, PartialEq)]
pub enum WhatsNewContent {
    Loading,
    Loaded(Vec<ReleaseEntry>),
    Failed,
}

impl WhatsNewContent {
    /// Keeps the versions up to the running one, in the order given. Nothing left counts as a
    /// failure.
    pub fn new(history: Vec<ReleaseEntry>, running: Option<AppVersion>) -> WhatsNewContent {
        let shown: Vec<ReleaseEntry> = match running {
            Some(running) => history.into_iter().filter(|e| e.version <= running).collect(),
            None => history,
        };
        if shown.is_empty() { WhatsNewContent::Failed } else { WhatsNewContent::Loaded(shown) }
    }
}
