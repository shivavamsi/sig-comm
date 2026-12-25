#![allow(clippy::panic, reason = "a test fails by panicking")]

use std::time::{Duration, SystemTime};

use sig_comm_core::assignment::{
    AccountIdentity, AppBinding, Assignment, Declared, Occasion, Plan, RouteRefusal, Routes, plan,
};
use sig_comm_core::link::AccountId;
use sig_comm_core::name::Name;

const ALEX: AccountId = AccountId::from_bytes([0xa1; 16]);
const BLAKE: AccountId = AccountId::from_bytes([0xb1; 16]);
const FIRST: AccountIdentity = AccountIdentity::from_bytes([1; 16]);
const REPLACEMENT: AccountIdentity = AccountIdentity::from_bytes([2; 16]);
const NOW: SystemTime = SystemTime::UNIX_EPOCH;

fn name(text: &str) -> Name {
    Name::parse(text).expect("a name")
}

fn app(app_name: &str, identity: Option<AccountIdentity>, chats: &[Option<AccountId>]) -> Declared {
    Declared {
        name: name(app_name),
        user_id: 502,
        identity,
        chats: chats.to_vec(),
    }
}

/// Random bytes that never repeat.
fn counter() -> impl FnMut() -> Option<[u8; 16]> {
    let mut next = 0_u8;
    move || {
        next += 1;
        Some([next; 16])
    }
}

fn planned(saved: &Routes, declared: &[Declared], occasion: Occasion) -> Plan {
    let mut random = counter();
    // Continued after what is already there, as real random bytes would not repeat.
    for _ in 0..50 {
        random();
    }
    plan(saved, declared, occasion, NOW, random).expect("planned")
}

fn first() -> Routes {
    let declared = [app("agent", Some(FIRST), &[Some(ALEX)])];
    plan(
        &Routes::default(),
        &declared,
        Occasion::Reload,
        NOW,
        counter(),
    )
    .expect("planned")
    .routes
}

fn binding<'a>(routes: &'a Routes, app_name: &str) -> &'a AppBinding {
    routes.binding(&name(app_name)).expect("bound")
}

#[test]
fn binds_a_new_app_and_assigns_its_chats() {
    let routes = first();

    assert_eq!(binding(&routes, "agent").identity, FIRST);
    assert_eq!(binding(&routes, "agent").scope.as_str().len(), 32);
    let assignment = routes.assignment_of(ALEX).expect("assigned");
    assert_eq!(assignment.app, name("agent"));
    assert_eq!(routes.assignment_of(BLAKE), None);
}

#[test]
fn keeps_the_scope_and_ids_while_nothing_changes() {
    let saved = first();
    let declared = [app("agent", Some(FIRST), &[Some(ALEX), Some(BLAKE)])];

    for occasion in [Occasion::Start, Occasion::Reload] {
        let routes = planned(&saved, &declared, occasion).routes;

        assert_eq!(binding(&routes, "agent"), binding(&saved, "agent"));
        assert_eq!(routes.assignment_of(ALEX), saved.assignment_of(ALEX));
        assert_ne!(
            routes.assignment_of(BLAKE).expect("new").id,
            routes.assignment_of(ALEX).expect("kept").id
        );
    }
}

#[test]
fn gives_a_moved_chat_a_new_id() {
    let saved = first();
    let declared = [
        app("agent", Some(FIRST), &[]),
        Declared {
            user_id: 503,
            ..app("terminal", Some(REPLACEMENT), &[Some(ALEX)])
        },
    ];

    let routes = planned(&saved, &declared, Occasion::Reload).routes;

    let moved = routes.assignment_of(ALEX).expect("assigned");
    assert_eq!(moved.app, name("terminal"));
    assert_ne!(moved.id, saved.assignment_of(ALEX).expect("assigned").id);
}

#[test]
fn forgets_a_removed_app_so_that_adding_it_again_starts_anew() {
    let saved = first();
    let without = planned(&saved, &[], Occasion::Reload).routes;
    assert_eq!(without, Routes::default());

    let declared = [app("agent", Some(FIRST), &[Some(ALEX)])];
    let again = planned(&without, &declared, Occasion::Reload).routes;

    assert_ne!(
        binding(&again, "agent").scope,
        binding(&saved, "agent").scope
    );
}

#[test]
fn admits_a_replaced_account_only_after_a_reload() {
    let saved = first();
    let declared = [app("agent", Some(REPLACEMENT), &[Some(ALEX)])];

    let restarted = planned(&saved, &declared, Occasion::Start);
    assert_eq!(restarted.routes, saved, "kept for the account it was");
    assert_eq!(restarted.admitted, []);

    let approved = planned(&saved, &declared, Occasion::Reload);
    assert_eq!(approved.admitted, [name("agent")]);
    let bound = binding(&approved.routes, "agent");
    assert_eq!(bound.identity, REPLACEMENT);
    assert_ne!(bound.scope, binding(&saved, "agent").scope);
    assert_ne!(
        approved.routes.assignment_of(ALEX).expect("assigned").id,
        saved.assignment_of(ALEX).expect("assigned").id
    );
}

#[test]
fn treats_another_user_id_as_another_account() {
    let saved = first();
    let declared = [Declared {
        user_id: 777,
        ..app("agent", Some(FIRST), &[Some(ALEX)])
    }];

    assert_eq!(planned(&saved, &declared, Occasion::Start).admitted, []);
    let approved = planned(&saved, &declared, Occasion::Reload).routes;
    assert_ne!(
        binding(&approved, "agent").scope,
        binding(&saved, "agent").scope
    );
}

#[test]
fn denies_an_account_that_cannot_be_checked() {
    let saved = first();
    let declared = [app("agent", None, &[Some(ALEX)])];

    let restarted = planned(&saved, &declared, Occasion::Start);
    assert_eq!(restarted.routes, saved);
    assert_eq!(restarted.admitted, []);

    assert_eq!(
        plan(&saved, &declared, Occasion::Reload, NOW, counter()),
        Err(RouteRefusal::Unverifiable(name("agent")))
    );
}

#[test]
fn keeps_the_chats_of_an_app_that_was_not_yet_bound_when_it_is() {
    let declared = [app("agent", None, &[Some(ALEX)])];
    let waiting = planned(&Routes::default(), &declared, Occasion::Start);
    assert_eq!(waiting.admitted, []);
    let waiting_id = waiting.routes.assignment_of(ALEX).expect("assigned").id;

    let declared = [app("agent", Some(FIRST), &[Some(ALEX)])];
    let bound = planned(&waiting.routes, &declared, Occasion::Start);

    assert_eq!(bound.admitted, [name("agent")]);
    assert_eq!(
        bound.routes.assignment_of(ALEX).expect("assigned").id,
        waiting_id
    );
}

#[test]
fn refuses_an_untrusted_chat_on_reload_and_leaves_it_out_at_start() {
    let declared = [app("agent", Some(FIRST), &[Some(ALEX), None])];

    assert_eq!(
        plan(
            &Routes::default(),
            &declared,
            Occasion::Reload,
            NOW,
            counter()
        ),
        Err(RouteRefusal::Untrusted(name("agent")))
    );
    let routes = planned(&Routes::default(), &declared, Occasion::Start).routes;
    assert_eq!(routes.assignments.len(), 1);
}

#[test]
fn drops_an_assignment_whose_contact_is_gone() {
    let mut routes = first();

    routes.keep_chats(|chat| chat != ALEX);

    assert_eq!(routes.assignment_of(ALEX), None);
    assert_eq!(routes.apps.len(), 1);
}

#[test]
fn says_when_no_random_bytes_can_be_had() {
    let declared = [app("agent", Some(FIRST), &[Some(ALEX)])];

    assert_eq!(
        plan(&Routes::default(), &declared, Occasion::Reload, NOW, || {
            None
        }),
        Err(RouteRefusal::NoRandomness)
    );
}

#[test]
fn keeps_a_removed_apps_binding_and_chats_also_from_an_app_that_now_names_one() {
    let declared = [app("agent", Some(FIRST), &[Some(ALEX), Some(BLAKE)])];
    let saved = planned(&Routes::default(), &declared, Occasion::Reload).routes;
    let other = [app("terminal", Some(REPLACEMENT), &[Some(BLAKE)])];
    let mut routes = planned(&saved, &other, Occasion::Start).routes;

    routes.keep_apps(&saved, &[name("agent")]);

    assert_eq!(binding(&routes, "agent"), binding(&saved, "agent"));
    assert_eq!(routes.assignment_of(ALEX), saved.assignment_of(ALEX));
    // The move waits until the removal is confirmed.
    assert_eq!(routes.assignment_of(BLAKE), saved.assignment_of(BLAKE));
    assert_eq!(routes.assignments.len(), 2);
}

#[test]
fn begins_an_assignment_when_the_chat_becomes_the_apps_and_keeps_that_while_it_stays() {
    let later = NOW + Duration::from_secs(10);
    let declared = [app("agent", Some(FIRST), &[Some(ALEX), Some(BLAKE)])];
    let mut random = counter();
    random();
    random();

    let routes = plan(&first(), &declared, Occasion::Reload, later, random)
        .expect("planned")
        .routes;

    assert_eq!(
        routes.assignment_of(ALEX).expect("assigned").since,
        Some(NOW)
    );
    let blake = routes.assignment_of(BLAKE).expect("assigned");
    assert_eq!(blake.since, Some(later));
    assert!(blake.began_after(Some(later - Duration::from_millis(1))));
    assert!(!blake.began_after(Some(later)));
    // A message that does not say when it was sent cannot be shown to be later.
    assert!(blake.began_after(None));
    let kept_before_this_was = Assignment {
        since: None,
        ..blake.clone()
    };
    assert!(!kept_before_this_was.began_after(Some(NOW)));
    assert!(!kept_before_this_was.began_after(None));
}
