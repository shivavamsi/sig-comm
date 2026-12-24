#![allow(clippy::panic, reason = "a test fails by panicking")]

use proptest::prelude::*;
use sig_comm_core::fair_share::{Usage, guaranteed, has_room, incoming_bytes};

const CAPACITY: Usage = Usage {
    places: 500,
    bytes: 1_000_000,
};

const fn usage(places: usize, bytes: u64) -> Usage {
    Usage { places, bytes }
}

fn room_for(app: Usage, others: &[Usage], bytes: u64) -> bool {
    has_room(
        CAPACITY,
        others.len() + 1,
        app,
        others,
        Usage::default(),
        bytes,
    )
}

#[test]
fn guarantees_each_app_an_equal_share_of_half() {
    assert_eq!(guaranteed(CAPACITY, 1), usage(250, 500_000));
    assert_eq!(guaranteed(CAPACITY, 2), usage(125, 250_000));
    assert_eq!(guaranteed(CAPACITY, 16), usage(15, 31_250));
}

#[test]
fn lets_one_app_alone_have_everything() {
    assert!(room_for(usage(499, 0), &[], 1));
    assert!(!room_for(usage(500, 0), &[], 1));
    assert!(room_for(usage(0, 999_999), &[], 1));
    assert!(!room_for(usage(0, 1_000_000), &[], 1));
}

#[test]
fn keeps_the_guaranteed_places_for_an_app_whatever_the_others_hold() {
    // The other app holds its own guarantee and the whole open half.
    let greedy = [usage(375, 0)];

    assert!(room_for(usage(124, 0), &greedy, 1));
    assert!(!room_for(usage(125, 0), &greedy, 1));
    assert!(!room_for(usage(375, 0), &[usage(125, 0)], 1));
}

#[test]
fn keeps_the_guaranteed_bytes_in_the_same_way() {
    let greedy = [usage(1, 750_000)];

    assert!(room_for(usage(1, 249_000), &greedy, 1_000));
    assert!(!room_for(usage(1, 249_000), &greedy, 1_001));
}

#[test]
fn counts_what_belongs_to_no_app_against_the_open_half() {
    let unowned = usage(250, 0);

    assert!(has_room(CAPACITY, 2, usage(124, 0), &[], unowned, 1));
    assert!(!has_room(CAPACITY, 2, usage(125, 0), &[], unowned, 1));
}

#[test]
fn has_no_room_when_no_app_is_configured() {
    assert!(!has_room(
        CAPACITY,
        0,
        Usage::default(),
        &[],
        Usage::default(),
        1
    ));
}

#[test]
fn leaves_half_of_the_room_for_new_work_to_waiting_texts() {
    assert_eq!(incoming_bytes(50_000_000), 22_500_000);
    assert_eq!(incoming_bytes(1_000_000), 0);
    assert_eq!(incoming_bytes(u64::MAX), 500 * 65_536);
}

proptest! {
    /// Whatever order texts arrive in, the total stays within bounds and every app can still
    /// reach its guarantee.
    #[test]
    fn never_overfills_and_never_starves(
        apps in 1..=16_usize,
        arrivals in prop::collection::vec((0..16_usize, 1..70_000_u64), 0..900),
    ) {
        let share = guaranteed(CAPACITY, apps);
        let mut held = vec![Usage::default(); apps];
        for (app, size) in arrivals {
            let app = app % apps;
            let mine = held[app];
            let mut others = held.clone();
            others.remove(app);
            let fits = has_room(CAPACITY, apps, mine, &others, Usage::default(), size);
            if mine.places < share.places && mine.bytes + size <= share.bytes {
                prop_assert!(fits, "inside its guarantee");
            }
            if fits {
                held[app] = usage(mine.places + 1, mine.bytes + size);
            }
        }
        let places: usize = held.iter().map(|held| held.places).sum();
        let bytes: u64 = held.iter().map(|held| held.bytes).sum();
        prop_assert!(places <= CAPACITY.places && bytes <= CAPACITY.bytes);
    }
}
