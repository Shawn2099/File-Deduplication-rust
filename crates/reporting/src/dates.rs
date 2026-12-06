//! Dates for reports: a fixed UTC offset (the PC's offset at export time) applied to every
//! timestamp, so one report never mixes offsets.

use time::{OffsetDateTime, UtcOffset};

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Clock {
    offset: UtcOffset,
}

impl Clock {
    pub const UTC: Clock = Clock {
        offset: UtcOffset::UTC,
    };

    /// The PC's current local offset (UTC if it cannot be read).
    pub fn local() -> Clock {
        let offset = UtcOffset::current_local_offset().unwrap_or(UtcOffset::UTC);
        Clock { offset }
    }

    pub fn with_offset_seconds(secs: i32) -> Clock {
        Clock {
            offset: UtcOffset::from_whole_seconds(secs).unwrap_or(UtcOffset::UTC),
        }
    }

    fn at(&self, unix: i64) -> Option<OffsetDateTime> {
        OffsetDateTime::from_unix_timestamp(unix)
            .ok()
            .map(|d| d.to_offset(self.offset))
    }

    /// `"UTC+05:30"`, or `"UTC"` for no offset.
    pub fn offset_label(&self) -> String {
        let secs = self.offset.whole_seconds();
        if secs == 0 {
            return "UTC".into();
        }
        let sign = if secs < 0 { '-' } else { '+' };
        let a = secs.abs();
        format!("UTC{sign}{:02}:{:02}", a / 3600, (a % 3600) / 60)
    }

    /// `"IST"` when the offset is exactly +05:30, otherwise the UTC label.
    pub fn short_zone(&self) -> String {
        if self.offset.whole_seconds() == 5 * 3600 + 30 * 60 {
            "IST".into()
        } else {
            self.offset_label()
        }
    }

    /// `"31 Mar 2024"`; empty when the timestamp is out of range.
    pub fn date(&self, unix: i64) -> String {
        self.at(unix)
            .map(|d| {
                format!(
                    "{} {} {}",
                    d.day(),
                    MONTHS[d.month() as usize - 1],
                    d.year()
                )
            })
            .unwrap_or_default()
    }

    /// `"6 Dec 2026, 14:32"`.
    pub fn date_time(&self, unix: i64) -> String {
        self.at(unix)
            .map(|d| {
                format!(
                    "{} {} {}, {:02}:{:02}",
                    d.day(),
                    MONTHS[d.month() as usize - 1],
                    d.year(),
                    d.hour(),
                    d.minute()
                )
            })
            .unwrap_or_default()
    }

    /// `"2024-03-31 14:05:12"` for spreadsheet cells (sorts as text); empty when unknown.
    pub fn iso(&self, unix: i64) -> String {
        self.at(unix)
            .map(|d| {
                format!(
                    "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
                    d.year(),
                    d.month() as u8,
                    d.day(),
                    d.hour(),
                    d.minute(),
                    d.second()
                )
            })
            .unwrap_or_default()
    }

    /// `"202612061505"` for the report id.
    pub fn stamp(&self, unix: i64) -> String {
        self.at(unix)
            .map(|d| {
                format!(
                    "{:04}{:02}{:02}{:02}{:02}",
                    d.year(),
                    d.month() as u8,
                    d.day(),
                    d.hour(),
                    d.minute()
                )
            })
            .unwrap_or_default()
    }

    pub fn year(&self, unix: i64) -> Option<i32> {
        self.at(unix).map(|d| d.year())
    }
}

/// Unix seconds of an RFC 3339 time such as `2026-12-06T10:15:30Z`.
pub fn parse_rfc3339(s: &str) -> Option<i64> {
    OffsetDateTime::parse(s, &time::format_description::well_known::Rfc3339)
        .ok()
        .map(|d| d.unix_timestamp())
}

pub fn now_unix() -> i64 {
    OffsetDateTime::now_utc().unix_timestamp()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_in_the_fixed_offset() {
        let t = parse_rfc3339("2026-12-06T09:02:00Z").unwrap();
        let ist = Clock::with_offset_seconds(19_800);
        assert_eq!(ist.date_time(t), "6 Dec 2026, 14:32");
        assert_eq!(ist.short_zone(), "IST");
        assert_eq!(ist.offset_label(), "UTC+05:30");
        assert_eq!(Clock::UTC.date_time(t), "6 Dec 2026, 09:02");
        assert_eq!(Clock::UTC.short_zone(), "UTC");
        assert_eq!(
            Clock::with_offset_seconds(-3600).offset_label(),
            "UTC-01:00"
        );
        assert_eq!(ist.date(1_711_929_600), "1 Apr 2024");
        assert_eq!(ist.iso(t), "2026-12-06 14:32:00");
        assert_eq!(ist.stamp(t), "202612061432");
        assert_eq!(ist.year(t), Some(2026));
    }
}
