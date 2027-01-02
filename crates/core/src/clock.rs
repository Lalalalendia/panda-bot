// Bounded proleptic Gregorian conversion for source timestamps; this is
// presentation only, never the canonical calculation of reporting windows.
pub fn timestamp(seconds: u64, offset: u64) -> Option<String> {
    let seconds = seconds
        .checked_add(offset)
        .filter(|v| *v <= 253_402_300_799)
        ?;
    let day = (seconds / 86_400) as i64 + 719_468;
    let era = day / 146_097;
    let doe = day - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let date = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = year + i64::from(month <= 2);
    Some(format!(
        "{year:04}-{month:02}-{date:02} {:02}:{:02}:{:02}",
        seconds / 3_600 % 24,
        seconds / 60 % 60,
        seconds % 60
    ))
}
