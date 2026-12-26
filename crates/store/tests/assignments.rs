//! The saved routes: which app has which chat, and what ties each app to its account.

#![allow(clippy::panic, reason = "a test fails by panicking")]

mod support;

use std::time::{Duration, SystemTime};

use sig_comm_core::account::{Credentials, DeviceId, NewLink};
use sig_comm_core::assignment::{AccountIdentity, AppBinding, Assignment, AssignmentId, Routes};
use sig_comm_core::chat_id::ChatId;
use sig_comm_core::client_request::ScopeId;
use sig_comm_core::limits::{Collection, DEFAULT_DATA_BUDGET_BYTES};
use sig_comm_core::link::{AccountId, LinkNumber};
use sig_comm_core::name::Name;
use sig_comm_store::{Purpose, Store, StoreError};
use support::{Folder, fill_to_the_last_page};

fn new_link() -> NewLink {
    NewLink {
        credentials: Credentials {
            account: AccountId::from_bytes([0xa1; 16]),
            device: DeviceId::new(2).expect("a device"),
            password: "password".to_owned(),
        },
        phone_identity: AccountId::from_bytes([0xb2; 16]),
        records: Vec::new(),
    }
}

fn linked(name: &str) -> (Folder, Store, LinkNumber) {
    let folder = Folder::new(name);
    let mut store = Store::open(folder.path(), DEFAULT_DATA_BUDGET_BYTES).expect("opens");
    let link = store
        .activate(&new_link(), SystemTime::now())
        .expect("linked");
    (folder, store, link)
}

fn name(text: &str) -> Name {
    Name::parse(text).expect("a name")
}

/// As many apps and chats as there may ever be, with names as long as they may be.
fn most() -> Routes {
    let app = |number: u8| name(&format!("an-app-with-a-long-name-------{number:02}"));
    Routes {
        apps: (0..16)
            .map(|number| AppBinding {
                name: app(number),
                user_id: 501 + u32::from(number),
                identity: AccountIdentity::from_bytes([number; 16]),
                scope: ScopeId::parse(&"f".repeat(64)).expect("a scope"),
            })
            .collect(),
        assignments: (0..500_u16)
            .map(|number| {
                let mut chat = [7; 16];
                chat[..2].copy_from_slice(&number.to_be_bytes());
                Assignment {
                    chat: ChatId::from_bytes(chat),
                    app: app(u8::try_from(number % 16).expect("small")),
                    id: AssignmentId::from_bytes(chat),
                    since: (number % 2 == 0).then(|| {
                        SystemTime::UNIX_EPOCH + Duration::from_millis(1 + u64::from(number))
                    }),
                }
            })
            .collect(),
    }
}

#[test]
fn has_no_routes_until_some_are_saved() {
    let (_folder, store, link) = linked("no-routes");

    assert_eq!(store.routes(link).expect("read"), Routes::default());
}

#[test]
fn keeps_the_largest_set_of_routes_across_a_restart() {
    let (folder, mut store, link) = linked("routes");
    store.save_routes(link, &most()).expect("saved");
    drop(store);

    let store = Store::open(folder.path(), DEFAULT_DATA_BUDGET_BYTES).expect("opens");

    assert_eq!(store.routes(link).expect("read"), most());
}

#[test]
fn changes_routes_even_when_no_new_work_fits() {
    let (_folder, mut store, link) = linked("routes-full");
    store.save_routes(link, &most()).expect("saved");
    fill_to_the_last_page(&mut store);

    store.save_routes(link, &Routes::default()).expect("saved");

    assert_eq!(store.routes(link).expect("read"), Routes::default());
}

#[test]
fn retires_the_routes_of_an_earlier_link() {
    let (_folder, mut store, link) = linked("routes-relink");
    store.save_routes(link, &most()).expect("saved");

    let next = store
        .activate(&new_link(), SystemTime::now())
        .expect("linked");
    store.retire_earlier_links().expect("retired");

    assert_eq!(store.routes(link).expect("read"), Routes::default());
    assert_eq!(store.routes(next).expect("read"), Routes::default());
}

#[test]
fn reads_routes_saved_without_when_each_assignment_began() {
    let (_folder, mut store, link) = linked("routes-earlier");
    // Version 1, no app, one assignment.
    let mut record = vec![1, 0, 0, 1];
    record.extend([7; 16]);
    record.push(5);
    record.extend(b"agent");
    record.extend([9; 16]);
    store
        .write(Purpose::NewWork, |transaction| {
            transaction.put_record(Collection::Routes, &link.key(&[]), &record)
        })
        .expect("written");

    let routes = store.routes(link).expect("read");

    let assignment = Assignment {
        chat: ChatId::from_bytes([7; 16]),
        app: name("agent"),
        id: AssignmentId::from_bytes([9; 16]),
        since: None,
    };
    assert_eq!(routes.assignments, [assignment]);
}

#[test]
fn refuses_routes_it_did_not_write() {
    let (_folder, mut store, link) = linked("routes-damaged");
    store
        .write(Purpose::NewWork, |transaction| {
            transaction.put_record(Collection::Routes, &link.key(&[]), &[1, 9, 9])
        })
        .expect("written");

    assert_eq!(store.routes(link), Err(StoreError::Unavailable));
}
