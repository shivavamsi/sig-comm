mod records;

use std::time::{Duration, SystemTime};

use sig_comm_signal::release::{
    MINIMUM_RELEASE_AGE, Refusal, SecurityException, check_release_age,
};

use records::{releases, table, time};

const ONE_DAY: Duration = Duration::from_hours(24);

fn published() -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_hours(500_000)
}

fn security_fix() -> SecurityException<'static> {
    SecurityException {
        reason: "fixes a published advisory",
        reviewer: "owner",
        revisit_by: published() + 30 * ONE_DAY,
    }
}

fn adopt_after(age: Duration, exception: Option<SecurityException<'_>>) -> Result<(), Refusal> {
    let adopted = published() + age;
    check_release_age(published(), adopted, exception, adopted)
}

#[test]
fn refuses_a_release_one_millisecond_short_of_seven_days() {
    let age = MINIMUM_RELEASE_AGE
        .checked_sub(Duration::from_millis(1))
        .expect("seven days is longer");
    assert_eq!(adopt_after(age, None), Err(Refusal::TooNew));
}

#[test]
fn accepts_a_release_at_exactly_seven_days() {
    assert_eq!(MINIMUM_RELEASE_AGE, 7 * ONE_DAY);
    assert_eq!(adopt_after(MINIMUM_RELEASE_AGE, None), Ok(()));
}

#[test]
fn refuses_adoption_dated_before_publication() {
    let adopted = published() - ONE_DAY;
    let refusal = check_release_age(published(), adopted, None, published());
    assert_eq!(refusal, Err(Refusal::TooNew));
}

#[test]
fn accepts_a_reviewed_security_fix_at_once() {
    assert_eq!(adopt_after(ONE_DAY, Some(security_fix())), Ok(()));
}

#[test]
fn refuses_an_exception_without_a_reason_or_reviewer() {
    let without_reason = SecurityException {
        reason: " ",
        ..security_fix()
    };
    let without_reviewer = SecurityException {
        reviewer: "",
        ..security_fix()
    };
    for exception in [without_reason, without_reviewer] {
        let refusal = adopt_after(ONE_DAY, Some(exception));
        assert_eq!(refusal, Err(Refusal::IncompleteException));
    }
}

#[test]
fn refuses_an_expired_exception_even_for_an_old_release() {
    let exception = security_fix();
    let adopted = published() + 10 * ONE_DAY;
    let refusal = check_release_age(published(), adopted, Some(exception), exception.revisit_by);
    assert_eq!(refusal, Err(Refusal::ExpiredException));
}

#[test]
fn every_recorded_release_was_old_enough_to_adopt() {
    let exceptions = table("Exceptions");
    let releases = releases();
    assert!(!releases.is_empty(), "no release is recorded");
    for release in releases {
        let exception = exceptions
            .iter()
            .find(|row| row[0] == release.name && row[1] == "age")
            .map(|row| SecurityException {
                reason: &row[2],
                reviewer: &row[3],
                revisit_by: time(&row[4]),
            });
        let verdict = check_release_age(
            release.published,
            release.adopted,
            exception,
            SystemTime::now(),
        );
        assert_eq!(verdict, Ok(()), "{} {}", release.name, release.version);
        assert!(
            release.adopted <= SystemTime::now(),
            "{} is dated ahead",
            release.name
        );
    }
}
