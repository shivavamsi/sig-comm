mod memory_records;

use std::time::{Duration, SystemTime};

use libsignal_protocol::{IdentityKeyPair, PublicKey};
use memory_records::MemoryRecords;
use rand::TryRngCore as _;
use sig_comm_core::key_supply::{
    KeyUpload, LARGEST_KEY_NUMBER, Needs, ONE_TIME_KEYS_PER_UPLOAD, UpkeepProgress,
};
use sig_comm_core::protocol_records::{KeyKind, OurIdentity, ProtocolRecords, RecordKey};
use sig_comm_signal::key_upload::{self, Generated};

const EVERYTHING: Needs = Needs {
    one_time: true,
    one_time_post_quantum: true,
    signed: true,
};
const SIGNED_ONLY: Needs = Needs {
    one_time: false,
    one_time_post_quantum: false,
    signed: true,
};

fn keys() -> IdentityKeyPair {
    IdentityKeyPair::generate(&mut rand::rngs::OsRng.unwrap_err())
}

fn now() -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000)
}

fn records_of(keys: &IdentityKeyPair) -> MemoryRecords {
    let mut records = MemoryRecords::default();
    let identity = RecordKey::Identity(OurIdentity::Account);
    records.save(identity, &keys.serialize()).expect("saved");
    records
}

/// Makes keys at `time` and saves them.
fn made_and_saved(
    records: &mut MemoryRecords,
    needs: Needs,
    progress: &mut UpkeepProgress,
    time: SystemTime,
) -> Generated {
    let made = key_upload::generate(records, OurIdentity::Account, needs, progress, time)
        .expect("generated");
    for (key, content) in &made.records {
        records.save(*key, content).expect("saved");
    }
    made
}

fn one_time_numbers(upload: &KeyUpload) -> Vec<u32> {
    upload.one_time.iter().map(|key| key.number).collect()
}

fn post_quantum_numbers(upload: &KeyUpload) -> Vec<u32> {
    let last_resort = upload.last_resort.iter();
    upload
        .one_time_post_quantum
        .iter()
        .chain(last_resort)
        .map(|key| key.number)
        .collect()
}

#[test]
fn makes_100_one_time_keys_of_each_kind_and_new_signed_keys() {
    let ours = keys();
    let mut records = records_of(&ours);
    let mut progress = UpkeepProgress::linked_at(now());

    let made = made_and_saved(&mut records, EVERYTHING, &mut progress, now());

    let per_upload = usize::try_from(ONE_TIME_KEYS_PER_UPLOAD).expect("small");
    assert_eq!(made.upload.one_time.len(), per_upload);
    assert_eq!(made.upload.one_time_post_quantum.len(), per_upload);
    let signed = [
        made.upload.signed.clone().expect("a signed key"),
        made.upload.last_resort.clone().expect("a last resort"),
    ];
    let identity = ours.identity_key().public_key();
    for key in signed.iter().chain(&made.upload.one_time_post_quantum) {
        assert!(identity.verify_signature(&key.public_key, &key.signature));
    }
    for key in &made.upload.one_time {
        assert!(PublicKey::deserialize(&key.public_key).is_ok());
    }
    assert_eq!(made.records.len(), 2 * per_upload + 2);
    assert_eq!(made.numbers.one_time, one_time_numbers(&made.upload));
    assert_eq!(made.numbers.signed, Some(signed[0].number));
    assert_eq!(made.numbers.last_resort, Some(signed[1].number));
}

#[test]
fn makes_only_what_is_needed() {
    let mut records = records_of(&keys());
    let mut progress = UpkeepProgress::linked_at(now());

    let made = made_and_saved(&mut records, SIGNED_ONLY, &mut progress, now());

    assert_eq!(made.upload.one_time.len(), 0);
    assert_eq!(made.upload.one_time_post_quantum.len(), 0);
    assert_eq!(made.records.len(), 2);
    assert_eq!(progress.last_one_time, 0);
}

#[test]
fn never_gives_two_keys_of_a_family_the_same_number() {
    let mut records = records_of(&keys());
    let mut progress = UpkeepProgress::linked_at(now());
    let first = made_and_saved(&mut records, EVERYTHING, &mut progress, now());

    let second = made_and_saved(&mut records, EVERYTHING, &mut progress, now());

    let mut one_time = [
        one_time_numbers(&first.upload),
        one_time_numbers(&second.upload),
    ]
    .concat();
    let mut post_quantum = [
        post_quantum_numbers(&first.upload),
        post_quantum_numbers(&second.upload),
    ]
    .concat();
    for numbers in [&mut one_time, &mut post_quantum] {
        assert!(
            numbers
                .iter()
                .all(|&number| (1..=LARGEST_KEY_NUMBER).contains(&number))
        );
        let count = numbers.len();
        numbers.sort_unstable();
        numbers.dedup();
        assert_eq!(numbers.len(), count);
    }
}

#[test]
fn skips_numbers_in_use_and_starts_again_after_the_largest() {
    let mut records = records_of(&keys());
    for (kind, number) in [
        (KeyKind::LastResort, LARGEST_KEY_NUMBER),
        (KeyKind::OneTimePostQuantum, 2),
        (KeyKind::Signed, 1),
    ] {
        let key = RecordKey::Key(OurIdentity::Account, kind, number);
        records.save(key, b"in use").expect("saved");
    }
    let mut progress = UpkeepProgress::linked_at(now());
    progress.last_post_quantum = LARGEST_KEY_NUMBER - 1;
    progress.last_signed = LARGEST_KEY_NUMBER;

    let made = key_upload::generate(
        &records,
        OurIdentity::Account,
        EVERYTHING,
        &mut progress,
        now(),
    )
    .expect("generated");

    let numbers = post_quantum_numbers(&made.upload);
    assert_eq!(numbers[..3], [1, 3, 4]);
    assert_eq!(made.numbers.signed, Some(2));
}

#[test]
fn gives_the_same_upload_again_from_the_saved_records() {
    let mut records = records_of(&keys());
    let mut progress = UpkeepProgress::linked_at(now());
    let made = made_and_saved(&mut records, EVERYTHING, &mut progress, now());

    let again = key_upload::rebuild(&records, OurIdentity::Account, &made.numbers);

    assert_eq!(again, Ok(Some(made.upload)));
}

#[test]
fn leaves_a_one_time_key_that_was_used_out_of_the_next_attempt() {
    let mut records = records_of(&keys());
    let mut progress = UpkeepProgress::linked_at(now());
    let made = made_and_saved(&mut records, EVERYTHING, &mut progress, now());
    for (kind, number) in [
        (KeyKind::OneTime, made.numbers.one_time[0]),
        (
            KeyKind::OneTimePostQuantum,
            made.numbers.one_time_post_quantum[0],
        ),
    ] {
        let used = RecordKey::Key(OurIdentity::Account, kind, number);
        records.remove(used).expect("removed");
    }

    let again = key_upload::rebuild(&records, OurIdentity::Account, &made.numbers)
        .expect("read")
        .expect("an upload");

    assert_eq!(again.one_time, made.upload.one_time[1..]);
    assert_eq!(
        again.one_time_post_quantum,
        made.upload.one_time_post_quantum[1..]
    );
    assert_eq!(again.signed, made.upload.signed);
}

#[test]
fn gives_no_upload_again_once_a_signed_key_is_gone() {
    for kind in [KeyKind::Signed, KeyKind::LastResort] {
        let mut records = records_of(&keys());
        let mut progress = UpkeepProgress::linked_at(now());
        let made = made_and_saved(&mut records, SIGNED_ONLY, &mut progress, now());
        let number = match kind {
            KeyKind::Signed => made.numbers.signed,
            _ => made.numbers.last_resort,
        };
        let gone = RecordKey::Key(OurIdentity::Account, kind, number.expect("made"));
        records.remove(gone).expect("removed");

        let again = key_upload::rebuild(&records, OurIdentity::Account, &made.numbers);

        assert_eq!(again, Ok(None), "{kind:?}");
    }
}

#[test]
fn knows_when_each_saved_key_was_made() {
    let mut records = records_of(&keys());
    let mut progress = UpkeepProgress::linked_at(now());
    made_and_saved(&mut records, EVERYTHING, &mut progress, now());
    let made_at = |kind| key_upload::made_at(&records, OurIdentity::Account, kind).expect("read");

    for (kind, count) in [
        (KeyKind::OneTime, 100),
        (KeyKind::Signed, 1),
        (KeyKind::OneTimePostQuantum, 100),
        (KeyKind::LastResort, 1),
    ] {
        assert_eq!(made_at(kind).len(), count, "{kind:?}");
        assert!(made_at(kind).iter().all(|&(_, at)| at == now()), "{kind:?}");
    }
}

#[test]
fn names_the_old_keys_to_remove_and_keeps_the_newest_five_of_the_signed_ones() {
    let mut records = records_of(&keys());
    let mut progress = UpkeepProgress::linked_at(now());
    let day = Duration::from_hours(24);
    let made: Vec<Generated> = (0..6)
        .map(|index| {
            let time = now() - day * (200 - index);
            made_and_saved(&mut records, SIGNED_ONLY, &mut progress, time)
        })
        .collect();
    let oldest = &made[0].numbers;
    let last_resort = oldest.last_resort.expect("made");

    let outdated = key_upload::outdated(&records, OurIdentity::Account, now());

    let account = OurIdentity::Account;
    assert_eq!(
        outdated,
        Ok(vec![
            RecordKey::Key(account, KeyKind::Signed, oldest.signed.expect("made")),
            RecordKey::Key(account, KeyKind::LastResort, last_resort),
            RecordKey::SeenBaseKeys(account, last_resort),
        ])
    );
    let soon = now() - day * 111;
    assert_eq!(
        key_upload::outdated(&records, account, soon),
        Ok(Vec::new())
    );
}
