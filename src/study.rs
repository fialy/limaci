//! A day in words ("Dec 21, 2026"), from Unix seconds. (Study sessions,
//! which this file was for, are gone from the app since 2026-12-31; their
//! rows stay in the library and sync: `learning_skills_store::study`.)

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/// `secs`'s day in local time ("Dec 21, 2026").
pub(crate) fn fmt_date(secs: i64) -> String {
    fmt_day(secs, crate::sidebar::utc_offset(secs))
}

/// `secs`'s day at `offset` seconds from UTC: "Dec 21, 2026".
fn fmt_day(secs: i64, offset: i64) -> String {
    let (y, m, d) = days_to_ymd((secs + offset).div_euclid(86_400));
    format!("{} {d}, {y}", MONTHS[(m - 1) as usize])
}

/// Civil days-from-epoch → (year, month, day). Howard Hinnant's algorithm.
pub(crate) fn days_to_ymd(days: i64) -> (i32, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = if m <= 2 { y + 1 } else { y } as i32;
    (y, m, d)
}

#[cfg(test)]
mod tests {
    use super::fmt_day;

    #[test]
    fn a_day_is_local_time_across_midnight() {
        // 2026-12-20 23:30 UTC.
        let t = 1_797_809_400;
        assert_eq!(fmt_day(t, 0), "Dec 20, 2026");
        assert_eq!(fmt_day(t, 3600), "Dec 21, 2026", "an hour east of UTC it's already the 21st");
        assert_eq!(fmt_day(t + 3600, -7200), "Dec 20, 2026", "00:30 UTC on the 21st, two hours west");
        assert_eq!(fmt_day(t + 3600, 0), "Dec 21, 2026");
    }
}
