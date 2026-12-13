//! Every day 1901-02-19 … 2100-12-31 as the Chinese calendar has it, one
//! line each: `2026-09-29 2026 8 0 19` (Gregorian date, lunar year, month,
//! leap 0/1, day). For checking chinese_calendar.rs against another
//! implementation, e.g. .NET's ChineseLunisolarCalendar.
use chrono::{Datelike, NaiveDate};
use lunar_lite::{solar_to_lunar, SolarDate};

fn main() {
    let mut d = NaiveDate::from_ymd_opt(1901, 2, 19).unwrap();
    let end = NaiveDate::from_ymd_opt(2100, 12, 31).unwrap();
    let mut out = String::new();
    while d <= end {
        let l = solar_to_lunar(SolarDate { year: d.year(), month: d.month() as u8, day: d.day() as u8 }).unwrap();
        out.push_str(&format!(
            "{} {} {} {} {}\n",
            d.format("%Y-%m-%d"),
            l.year,
            l.month,
            u8::from(l.is_leap_month),
            l.day
        ));
        d = d.succ_opt().unwrap();
    }
    print!("{out}");
}
