use super::*;

#[test]
fn pc_is_exact_and_handles_signed_extremes() {
    for (minor, expected) in [
        (0, "0 PC"),
        (125, "1,25 PC"),
        (-1, "-0,01 PC"),
        (-100, "-1 PC"),
        (i64::MIN, "-92233720368547758,08 PC"),
        (i64::MAX, "92233720368547758,07 PC"),
    ] {
        assert_eq!(finance::pc(minor), expected);
    }
}

#[test]
fn utc_and_moscow_timestamp_boundaries() -> Result<(), Error> {
    assert_eq!(timestamp(0, 0)?, "1970-01-01 00:00:00");
    assert_eq!(timestamp(951_782_400, 0)?, "2000-02-29 00:00:00");
    assert_eq!(timestamp(75_600, 10_800)?, "1970-01-02 00:00:00");
    assert_eq!(timestamp(253_402_300_799, 0)?, "9999-12-31 23:59:59");
    assert_eq!(timestamp(u64::MAX, 10_800), Err(Error::Invalid));
    Ok(())
}
