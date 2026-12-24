//! A time of day as people read it.

use std::time::{Duration, SystemTime};

use sig_comm_core::calendar::utc;

#[test]
fn writes_a_time_as_date_and_time_in_utc() {
    for (seconds, written) in [
        (0, "1970-01-01 00:00:00"),
        (951_827_696, "2000-02-29 12:34:56"),
        (1_798_761_599, "2026-12-31 23:59:59"),
        (1_798_761_600, "2027-01-01 00:00:00"),
        (4_107_542_399, "2100-02-28 23:59:59"),
        (4_107_542_400, "2100-03-01 00:00:00"),
    ] {
        assert_eq!(
            utc(SystemTime::UNIX_EPOCH + Duration::from_secs(seconds)),
            written
        );
    }
}
