use chrono::{DateTime, FixedOffset, NaiveTime, TimeZone, Timelike};

use crate::error::{CommuteError, Result};

pub fn hk_offset() -> FixedOffset {
    FixedOffset::east_opt(8 * 3600).expect("UTC+8")
}

pub fn parse_eta(raw: &str) -> Result<DateTime<FixedOffset>> {
    DateTime::parse_from_rfc3339(raw).map_err(|e| CommuteError::Data(format!("invalid eta {raw}: {e}")))
}

pub fn parse_hhmm_on_date(
    hhmm: &str,
    day: DateTime<FixedOffset>,
) -> Result<DateTime<FixedOffset>> {
    let time = NaiveTime::parse_from_str(hhmm, "%H:%M")
        .map_err(|e| CommuteError::InvalidArgument(format!("invalid HH:MM {hhmm}: {e}")))?;
    let date = day.date_naive();
    let naive = date.and_time(time);
    hk_offset()
        .from_local_datetime(&naive)
        .single()
        .ok_or_else(|| CommuteError::InvalidArgument(format!("ambiguous local time {hhmm}")))
}

/// Resolve `HH:MM` onto today, or tomorrow when that clock time is already well past.
pub fn resolve_hhmm(
    hhmm: &str,
    now: DateTime<FixedOffset>,
) -> Result<DateTime<FixedOffset>> {
    let mut target = parse_hhmm_on_date(hhmm, now)?;
    if target < now - chrono::Duration::minutes(20) {
        target += chrono::Duration::days(1);
    }
    Ok(target)
}

/// Floor a timestamp to a 15-minute bucket label `HH:MM`.
pub fn time_bucket_15(ts: DateTime<FixedOffset>) -> String {
    let minute = (ts.minute() / 15) * 15;
    format!("{:02}:{:02}", ts.hour(), minute)
}

pub fn adjacent_buckets(bucket: &str) -> Vec<String> {
    let Ok(time) = NaiveTime::parse_from_str(bucket, "%H:%M") else {
        return Vec::new();
    };
    let mins = time.hour() * 60 + time.minute();
    let mut out = Vec::new();
    if mins >= 15 {
        let prev = mins - 15;
        out.push(format!("{:02}:{:02}", prev / 60, prev % 60));
    }
    if mins + 15 < 24 * 60 {
        let next = mins + 15;
        out.push(format!("{:02}:{:02}", next / 60, next % 60));
    }
    out
}

pub fn minutes_between(later: DateTime<FixedOffset>, earlier: DateTime<FixedOffset>) -> i32 {
    later.signed_duration_since(earlier).num_minutes() as i32
}

pub fn ceil_minutes_until(later: DateTime<FixedOffset>, earlier: DateTime<FixedOffset>) -> u16 {
    let secs = later.signed_duration_since(earlier).num_seconds();
    if secs <= 0 {
        0
    } else {
        ((secs + 59) / 60) as u16
    }
}

pub fn add_minutes(ts: DateTime<FixedOffset>, mins: u16) -> DateTime<FixedOffset> {
    ts + chrono::Duration::minutes(i64::from(mins))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bucket_floors_to_15() {
        let ts = parse_eta("2026-12-30T08:07:00+08:00").unwrap();
        assert_eq!(time_bucket_15(ts), "08:00");
        let ts = parse_eta("2026-12-30T08:15:00+08:00").unwrap();
        assert_eq!(time_bucket_15(ts), "08:15");
    }
}
