//! What the History window shows, without drawing it (Swift `HistoryModel.swift` and the texts of
//! `HistoryWindow.swift`): the filters, the day groups, and each tile's words.

use cornermark_core::capture_store::{CaptureFilter, CaptureRecord, REFERENCE_DATE, VideoFormat};
use cornermark_core::document::CaptureKind;
use cornermark_l10n::{tr, tr_args, tr_plural};

use crate::capture::overlay::{readout_number, readout_size};

/// The filters above the grid, in Swift's order (`HistoryFilter`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum HistoryFilter {
    #[default]
    All,
    Area,
    Window,
    Fullscreen,
    Scrolling,
    Timed,
    Imported,
    Recordings,
}

impl HistoryFilter {
    pub const ALL: [HistoryFilter; 8] = [
        HistoryFilter::All,
        HistoryFilter::Area,
        HistoryFilter::Window,
        HistoryFilter::Fullscreen,
        HistoryFilter::Scrolling,
        HistoryFilter::Timed,
        HistoryFilter::Imported,
        HistoryFilter::Recordings,
    ];

    /// Swift's raw value: the filter's index.
    pub fn index(self) -> usize {
        HistoryFilter::ALL.iter().position(|f| *f == self).unwrap_or(0)
    }

    pub fn from_index(i: usize) -> HistoryFilter {
        HistoryFilter::ALL.get(i).copied().unwrap_or_default()
    }

    pub fn title(self) -> String {
        match self {
            HistoryFilter::All => tr("All"),
            HistoryFilter::Area => kind_title(CaptureKind::Area),
            HistoryFilter::Window => kind_title(CaptureKind::Window),
            HistoryFilter::Fullscreen => kind_title(CaptureKind::Fullscreen),
            HistoryFilter::Scrolling => kind_title(CaptureKind::Scrolling),
            HistoryFilter::Timed => kind_title(CaptureKind::Timed),
            HistoryFilter::Imported => kind_title(CaptureKind::Imported),
            HistoryFilter::Recordings => tr("Recordings"),
        }
    }

    /// The kind filters list pictures. Recordings have their own filter, whatever they filmed.
    pub fn capture_filter(self) -> CaptureFilter {
        let pictures = |kind| CaptureFilter { kinds: Some(vec![kind]), recordings: Some(false), ..CaptureFilter::default() };
        match self {
            HistoryFilter::All => CaptureFilter::default(),
            HistoryFilter::Area => pictures(CaptureKind::Area),
            HistoryFilter::Window => pictures(CaptureKind::Window),
            HistoryFilter::Fullscreen => pictures(CaptureKind::Fullscreen),
            HistoryFilter::Scrolling => pictures(CaptureKind::Scrolling),
            HistoryFilter::Timed => pictures(CaptureKind::Timed),
            HistoryFilter::Imported => pictures(CaptureKind::Imported),
            HistoryFilter::Recordings => CaptureFilter { recordings: Some(true), ..CaptureFilter::default() },
        }
    }

    /// "5 captures", or "5 recordings" under the Recordings filter.
    pub fn count_text(self, count: usize) -> String {
        let n = count as i64;
        if self == HistoryFilter::Recordings {
            tr_plural("{count} recording", "{count} recordings", n)
        } else {
            tr_plural("{count} capture", "{count} captures", n)
        }
    }
}

/// A kind's name (Swift `CaptureKind.title`).
pub fn kind_title(kind: CaptureKind) -> String {
    match kind {
        CaptureKind::Area => tr("Area"),
        CaptureKind::Window => tr("Window"),
        CaptureKind::Fullscreen => tr("Fullscreen"),
        CaptureKind::Scrolling => tr("Scrolling"),
        CaptureKind::Timed => tr("Timer"),
        CaptureKind::Imported => tr("Imported"),
    }
}

/// What a recording is called (Swift `RecordedVideo.Format.noun`): "GIF", else "Recording".
pub fn video_noun(format: VideoFormat) -> String {
    if format == VideoFormat::Gif { "GIF".to_owned() } else { tr("Recording") }
}

/// The glyph beside a recording's length.
pub fn video_symbol(format: VideoFormat) -> &'static str {
    if format == VideoFormat::Gif { "photo.stack.fill" } else { "video.fill" }
}

/// "1:05" or "1:02:05" in the language's digits (Swift `ImageOutput.durationText`).
pub fn duration_text(seconds: f64) -> String {
    let s = if seconds.is_finite() { seconds.max(0.0) as i64 } else { 0 };
    let two = |n: i64| {
        let text = readout_number(n);
        if n < 10 { format!("{}{text}", readout_number(0)) } else { text }
    };
    if s >= 3600 {
        format!("{}:{}:{}", readout_number(s / 3600), two((s / 60) % 60), two(s % 60))
    } else {
        format!("{}:{}", readout_number(s / 60), two(s % 60))
    }
}

/// "2880 × 1800" (Swift `ImageOutput.dimensionText`).
pub fn dimension_text(record: &CaptureRecord) -> String {
    readout_size(record.pixel_size.width.trunc(), record.pixel_size.height.trunc())
}

/// A tile's title: "Area  ·  2880 × 1800", or the recording's noun for a recording.
pub fn tile_title(record: &CaptureRecord) -> String {
    let name = record.video.as_ref().map_or_else(|| kind_title(record.kind), |v| video_noun(v.format));
    format!("{name}  \u{00B7}  {}", dimension_text(record))
}

/// What assistive technology reads for a tile: "Window capture, 14:30:10", or for a recording
/// "Recording, 1:15, 14:30:10".
pub fn tile_label(record: &CaptureRecord, date: &str) -> String {
    match &record.video {
        Some(v) => tr_args(
            "{kind}, {duration}, {date}",
            &[("kind", video_noun(v.format).into()), ("duration", duration_text(v.duration).into()), ("date", date.into())],
        ),
        None => tr_args("{kind} capture, {date}", &[("kind", kind_title(record.kind).into()), ("date", date.into())]),
    }
}

/// Day arithmetic in a time zone (Swift `Calendar`). Times are seconds after 1970.
pub trait Calendar {
    /// The zone's offset from UTC at `unix`, in seconds (east positive).
    fn offset(&self, unix: f64) -> i64;

    /// Midnight of the day `unix` falls on.
    fn start_of_day(&self, unix: f64) -> f64 {
        let offset = self.offset(unix) as f64;
        // Midnight on the local clock, then back to UTC with the offset in force at that midnight.
        let midnight = ((unix + offset) / 86_400.0).floor() * 86_400.0;
        midnight - self.offset(midnight - offset) as f64
    }

    /// Midnight `days` days from the midnight `day`, across any change of offset.
    fn adding_days(&self, day: f64, days: i64) -> f64 {
        let naive = day + days as f64 * 86_400.0;
        naive + (self.offset(day) - self.offset(naive)) as f64
    }

    fn same_day(&self, a: f64, b: f64) -> bool {
        self.start_of_day(a) == self.start_of_day(b)
    }
}

/// UTC (tests and fixtures).
pub struct Utc;

impl Calendar for Utc {
    fn offset(&self, _: f64) -> i64 {
        0
    }
}

/// The system's time zone.
pub struct LocalCalendar;

impl Calendar for LocalCalendar {
    fn offset(&self, unix: f64) -> i64 {
        cornermark_platform::local_time(unix.floor() as i64).1
    }
}

/// One day group of the grid.
#[derive(Clone, Debug, PartialEq)]
pub struct Section {
    pub title: String,
    pub records: Vec<CaptureRecord>,
}

/// `records` (newest first) in day groups: Today, Yesterday, Previous 7 Days, Earlier; empty
/// groups are left out (Swift `HistoryGrouping.sections`). `now` counts from 1970.
pub fn sections(records: &[CaptureRecord], now: f64, calendar: &dyn Calendar) -> Vec<Section> {
    let today = calendar.start_of_day(now);
    let yesterday = calendar.adding_days(today, -1);
    let week_ago = calendar.adding_days(today, -7);
    type Bucket = (String, Box<dyn Fn(f64) -> bool>);
    let buckets: [Bucket; 4] = [
        (tr("Today"), Box::new(move |t| t >= today)),
        (tr("Yesterday"), Box::new(move |t| t >= yesterday && t < today)),
        (tr("Previous 7 Days"), Box::new(move |t| t >= week_ago && t < yesterday)),
        (tr("Earlier"), Box::new(move |t| t < week_ago)),
    ];
    buckets
        .into_iter()
        .filter_map(|(title, matches)| {
            let hit: Vec<CaptureRecord> = records.iter().filter(|r| matches(r.created_unix())).cloned().collect();
            (!hit.is_empty()).then_some(Section { title, records: hit })
        })
        .collect()
}

/// The date under a tile: the time with seconds for today, else day, month and time, in the
/// locale's own calendar (Swift `HistoryItem.timeText`). `utc` writes it in UTC (tests).
pub fn time_text(created_unix: f64, now_unix: f64, calendar: &dyn Calendar, utc: bool) -> String {
    let template = if calendar.same_day(created_unix, now_unix) { "HH:mm:ss" } else { "d MMM HH:mm" };
    cornermark_platform::format_date(created_unix, template, cornermark_l10n::current().locale_tag(), false, utc)
}

/// A recent capture's date in the menu panel: abbreviated date and short time in the user's
/// calendar (Swift `MenuPanelModel.dateText`, `Date.FormatStyle(date: .abbreviated, time: .shortened)`).
pub fn menu_date_text_in(unix: f64, utc: bool) -> String {
    cornermark_platform::format_date(unix, "yMMMdjmm", cornermark_l10n::current().locale_tag(), true, utc)
}

/// [`menu_date_text_in`] in the system's time zone: the menu panel's `date_text`.
pub fn menu_date_text(unix: f64) -> String {
    menu_date_text_in(unix, false)
}

/// Seconds since 2001 for `unix`.
pub fn since_reference(unix: f64) -> f64 {
    unix - REFERENCE_DATE
}
