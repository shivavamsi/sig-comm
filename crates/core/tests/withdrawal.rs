//! Which waiting work each change of trust or of assignments leaves without permission.

use sig_comm_core::assignment::{AccountIdentity, AssignmentId, Declared, Occasion, Routes, plan};
use sig_comm_core::link::AccountId;
use sig_comm_core::name::Name;
use sig_comm_core::withdrawal::still_covered;

const ALEX: AccountId = AccountId::from_bytes([0x1a; 16]);
const SAM: AccountId = AccountId::from_bytes([0x5a; 16]);

fn app(name: &str, user_id: u32, account: u8, chats: &[AccountId]) -> Declared {
    Declared {
        name: Name::parse(name).expect("a name"),
        user_id,
        identity: Some(AccountIdentity::from_bytes([account; 16])),
        chats: chats.iter().map(|&chat| Some(chat.into())).collect(),
    }
}

/// The routes that a reload makes of `declared`, with IDs that no earlier call has given out.
fn reloaded(saved: &Routes, declared: &[Declared]) -> Routes {
    static GIVEN: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(1);
    let random = || {
        let next = GIVEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        Some([next; 16])
    };
    plan(
        saved,
        declared,
        Occasion::Reload,
        std::time::SystemTime::UNIX_EPOCH,
        random,
    )
    .expect("planned")
    .routes
}

fn id_of(routes: &Routes, chat: AccountId) -> AssignmentId {
    routes.assignment_of(chat.into()).expect("assigned").id
}

/// Two apps with one chat each, and the IDs their waiting work is accepted under.
fn two_apps() -> (Routes, AssignmentId, AssignmentId) {
    let declared = [
        app("agent", 502, 1, &[ALEX]),
        app("terminal", 503, 2, &[SAM]),
    ];
    let routes = reloaded(&Routes::default(), &declared);
    let (alex, sam) = (id_of(&routes, ALEX), id_of(&routes, SAM));
    (routes, alex, sam)
}

#[test]
fn keeps_all_work_when_something_else_changes() {
    let (before, alex, sam) = two_apps();

    let after = reloaded(
        &before,
        &[
            app("agent", 502, 1, &[ALEX]),
            app("terminal", 503, 2, &[SAM]),
            app("bot", 504, 3, &[]),
        ],
    );

    assert!(still_covered(&after, alex) && still_covered(&after, sam));
}

#[test]
fn takes_back_the_work_of_a_chat_that_moves_and_keeps_the_rest() {
    let (before, alex, sam) = two_apps();

    let moved = reloaded(
        &before,
        &[
            app("agent", 502, 1, &[]),
            app("terminal", 503, 2, &[SAM, ALEX]),
        ],
    );
    let back = reloaded(
        &moved,
        &[
            app("agent", 502, 1, &[ALEX]),
            app("terminal", 503, 2, &[SAM]),
        ],
    );

    assert!(!still_covered(&moved, alex));
    assert!(!still_covered(&back, alex));
    assert!(still_covered(&moved, sam) && still_covered(&back, sam));
}

#[test]
fn takes_back_the_work_of_a_removed_contact_also_once_approved_again() {
    let (before, alex, sam) = two_apps();
    let mut removed = before;

    removed.keep_chats(|chat| chat != ALEX.into());
    let approved_again = reloaded(
        &removed,
        &[
            app("agent", 502, 1, &[ALEX]),
            app("terminal", 503, 2, &[SAM]),
        ],
    );

    assert!(!still_covered(&removed, alex));
    assert!(!still_covered(&approved_again, alex));
    assert!(still_covered(&approved_again, sam));
}

#[test]
fn takes_back_the_work_of_an_app_whose_computer_account_was_replaced() {
    let (before, alex, sam) = two_apps();

    let after = reloaded(
        &before,
        &[
            app("agent", 502, 9, &[ALEX]),
            app("terminal", 503, 2, &[SAM]),
        ],
    );

    assert!(!still_covered(&after, alex));
    assert!(still_covered(&after, sam));
}

#[test]
fn takes_back_the_work_of_a_removed_app_whatever_takes_its_name() {
    let (before, alex, _) = two_apps();

    let without = reloaded(&before, &[app("terminal", 503, 2, &[SAM])]);
    let again = reloaded(
        &without,
        &[
            app("agent", 502, 1, &[ALEX]),
            app("terminal", 503, 2, &[SAM]),
        ],
    );

    assert!(!still_covered(&without, alex));
    assert!(!still_covered(&again, alex));
}
