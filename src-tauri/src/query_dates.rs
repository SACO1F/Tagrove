//! Absolute UTC bounds derived from explicit IANA timezone and calendar dates.
use crate::{
    model::{err, Result},
    query_plan::{DateBasis, DateConstraint},
};
use chrono::{DateTime, Datelike, Duration, NaiveDate, TimeZone, Utc};
use chrono_tz::Tz;

pub fn timezone(name: &str) -> Result<Tz> {
    name.parse().map_err(|_| {
        err(
            "INVALID_FILTER",
            "时区无效，请使用 IANA 名称，例如 Asia/Shanghai",
        )
    })
}
fn boundary(tz: Tz, date: NaiveDate) -> Result<i64> {
    let local = date
        .and_hms_opt(0, 0, 0)
        .ok_or_else(|| err("INVALID_FILTER", "日期超出范围"))?;
    // Fail closed on skipped/ambiguous local midnight, rather than silently pick
    // an offset. Normal DST days with unique midnight yield 23/25-hour intervals.
    tz.from_local_datetime(&local)
        .single()
        .map(|d| d.timestamp_millis())
        .ok_or_else(|| err("INVALID_FILTER", "该日期在所选时区的午夜不存在或有歧义"))
}
fn month(year: i32, month: u32) -> Result<NaiveDate> {
    NaiveDate::from_ymd_opt(year, month, 1).ok_or_else(|| err("INVALID_FILTER", "月份超出范围"))
}
pub fn range(period: &str, anchor: i64, zone: &str, basis: DateBasis) -> Result<DateConstraint> {
    let tz = timezone(zone)?;
    let date = DateTime::<Utc>::from_timestamp_millis(anchor)
        .ok_or_else(|| err("INVALID_FILTER", "时间超出范围"))?
        .with_timezone(&tz)
        .date_naive();
    let shift = |d: NaiveDate, n: i64| {
        d.checked_add_signed(Duration::days(n))
            .ok_or_else(|| err("INVALID_FILTER", "日期超出范围"))
    };
    let next_month = |d: NaiveDate| {
        if d.month() == 12 {
            month(d.year() + 1, 1)
        } else {
            month(d.year(), d.month() + 1)
        }
    };
    let (from, to) = match period {
        "今天" => (date, shift(date, 1)?),
        "昨天" => (shift(date, -1)?, date),
        "本月" => {
            let first = month(date.year(), date.month())?;
            (first, next_month(first)?)
        }
        "上个月" => {
            let first = month(date.year(), date.month())?;
            let previous = if date.month() == 1 {
                month(date.year() - 1, 12)?
            } else {
                month(date.year(), date.month() - 1)?
            };
            (previous, first)
        }
        "今年" => (month(date.year(), 1)?, month(date.year() + 1, 1)?),
        "去年" => (month(date.year() - 1, 1)?, month(date.year(), 1)?),
        "本周" | "上周" => {
            let monday = shift(date, -(date.weekday().num_days_from_monday() as i64))?;
            if period == "上周" {
                (shift(monday, -7)?, monday)
            } else {
                (monday, shift(monday, 7)?)
            }
        }
        _ => return Err(err("INVALID_FILTER", "未知日历范围")),
    };
    Ok(DateConstraint {
        basis,
        from: Some(boundary(tz, from)?),
        to_exclusive: Some(boundary(tz, to)?),
        timezone: zone.into(),
    })
}
pub fn label(date: &DateConstraint) -> Result<String> {
    let tz = timezone(&date.timezone)?;
    let format = |value: Option<i64>| -> Result<String> {
        match value {
            None => Ok("不限".into()),
            Some(value) => Ok(DateTime::<Utc>::from_timestamp_millis(value)
                .ok_or_else(|| err("INVALID_FILTER", "时间超出可显示范围"))?
                .with_timezone(&tz)
                .format("%Y-%m-%d %H:%M:%S %:z")
                .to_string()),
        }
    };
    Ok(format!(
        "{}：[{}, {}) · {}",
        match date.basis {
            DateBasis::Added => "加入时间",
            DateBasis::Modified => "修改时间",
            DateBasis::Viewed => "查看时间",
        },
        format(date.from)?,
        format(date.to_exclusive)?,
        date.timezone
    ))
}

#[cfg(test)]
#[path = "query_dates_tests.rs"]
mod tests;
