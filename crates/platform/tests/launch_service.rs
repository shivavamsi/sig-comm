//! The service counts as stopped only when launchd says that it has no such service.

use std::cell::RefCell;

use sig_comm_platform::macos::launch_service::stop_through;

/// What `launchctl print` ends with for a loaded service, and for one that is not there.
const LOADED: Option<i32> = Some(0);
const ABSENT: Option<i32> = Some(113);

/// Stops a service whose `print` gives these answers in turn. Returns the outcome and what was
/// asked of launchd.
fn stop_with(answers: &[Option<i32>]) -> (bool, Vec<String>) {
    let asked = RefCell::new(Vec::new());
    let answers = RefCell::new(answers.iter());
    let outcome = stop_through("com.example.service", |arguments| {
        let verb = arguments.first().copied().unwrap_or_default().to_owned();
        asked.borrow_mut().push(verb.clone());
        match verb.as_str() {
            "print" => answers.borrow_mut().next().copied().expect("an answer"),
            _ => Some(0),
        }
    });
    (outcome.is_ok(), asked.into_inner())
}

#[test]
fn has_nothing_to_do_where_launchd_has_no_such_service() {
    assert_eq!(stop_with(&[ABSENT]), (true, vec!["print".to_owned()]));
}

#[test]
fn stops_a_loaded_service_and_waits_until_it_is_gone() {
    let (is_stopped, asked) = stop_with(&[LOADED, LOADED, ABSENT]);
    assert!(is_stopped);
    assert_eq!(asked, ["print", "bootout", "print", "print"]);
}

/// A question without an answer, as after a time limit, and an answer that means something else.
#[test]
fn takes_no_failed_question_for_a_stopped_service() {
    for failed in [None, Some(1), Some(64)] {
        assert!(!stop_with(&[failed]).0, "asked first: {failed:?}");
        assert!(
            !stop_with(&[LOADED, failed]).0,
            "after asking to stop: {failed:?}"
        );
    }
}
