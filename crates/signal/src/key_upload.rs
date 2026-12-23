//! Makes the keys others need to start a conversation with us, keeps their private halves as
//! records and gives their public halves in the form an upload takes.
//!
//! A one-time key's record starts with the time it was made, which Signal's own record of it has
//! no place for.

use std::collections::HashSet;
use std::time::{Duration, SystemTime};

use libsignal_protocol::{
    GenericSignedPreKey, IdentityKeyPair, KeyPair, KyberPreKeyId, KyberPreKeyRecord, PreKeyId,
    PreKeyRecord, SignedPreKeyId, SignedPreKeyRecord, Timestamp, kem,
};
use rand::{Rng, TryRngCore as _};
use sig_comm_core::key_supply::{
    KeyNumbers, KeyUpload, LARGEST_KEY_NUMBER, Needs, ONE_TIME_KEY_RETENTION,
    ONE_TIME_KEYS_PER_UPLOAD, PublicPreKey, Retention, SIGNED_KEY_RETENTION, SignedPublicKey,
    UpkeepProgress, next_key_number, removable,
};
use sig_comm_core::protocol_records::{
    KeyKind, OurIdentity, ProtocolRecords, RecordKey, RecordsFailure,
};

const TIME_BYTES: usize = 8;

/// New keys: what to save, what to upload and the numbers that name them.
#[derive(Default)]
pub struct Generated {
    pub records: Vec<(RecordKey, Vec<u8>)>,
    pub numbers: KeyNumbers,
    pub upload: KeyUpload,
}

/// The records are private keys.
impl std::fmt::Debug for Generated {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("Generated(..)")
    }
}

/// The library's record inside the record of a one-time key.
pub(crate) fn one_time_record(content: &[u8]) -> Option<&[u8]> {
    content.get(TIME_BYTES..)
}

fn unusable<Cause>(_cause: Cause) -> RecordsFailure {
    RecordsFailure
}

fn milliseconds_since_1970(time: SystemTime) -> u64 {
    let since = time
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default();
    u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
}

fn time_at(milliseconds: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH
        .checked_add(Duration::from_millis(milliseconds))
        .unwrap_or(SystemTime::UNIX_EPOCH)
}

/// Gives out numbers of one family of keys, none of them in use.
struct Numbers<'last> {
    last: &'last mut u32,
    taken: HashSet<u32>,
}

impl<'last> Numbers<'last> {
    fn new(
        records: &dyn ProtocolRecords,
        identity: OurIdentity,
        family: &[KeyKind],
        last: &'last mut u32,
    ) -> Result<Self, RecordsFailure> {
        let mut taken = HashSet::new();
        for &kind in family {
            taken.extend(records.key_numbers(identity, kind)?);
        }
        Ok(Self { last, taken })
    }

    fn next(&mut self) -> u32 {
        if *self.last == 0 {
            let mut random = rand::rngs::OsRng.unwrap_err();
            *self.last = random.random_range(1..=LARGEST_KEY_NUMBER);
        }
        // A family holds far fewer keys than there are numbers.
        loop {
            *self.last = next_key_number(*self.last);
            if self.taken.insert(*self.last) {
                return *self.last;
            }
        }
    }
}

/// What every new key needs.
struct Maker {
    identity: OurIdentity,
    keys: IdentityKeyPair,
    now: Timestamp,
}

impl Maker {
    fn sign(&self, public_key: &[u8]) -> Result<Vec<u8>, RecordsFailure> {
        let mut random = rand::rngs::OsRng.unwrap_err();
        let signature = self
            .keys
            .private_key()
            .calculate_signature(public_key, &mut random)
            .map_err(unusable)?;
        Ok(signature.into_vec())
    }

    fn one_time(&self, number: u32, made: &mut Generated) -> Result<(), RecordsFailure> {
        let pair = KeyPair::generate(&mut rand::rngs::OsRng.unwrap_err());
        let record = PreKeyRecord::new(PreKeyId::from(number), &pair);
        let content = [
            self.now.epoch_millis().to_be_bytes().as_slice(),
            &record.serialize().map_err(unusable)?,
        ]
        .concat();
        let key = RecordKey::Key(self.identity, KeyKind::OneTime, number);
        made.records.push((key, content));
        made.numbers.one_time.push(number);
        made.upload.one_time.push(PublicPreKey {
            number,
            public_key: pair.public_key.serialize().to_vec(),
        });
        Ok(())
    }

    fn post_quantum(
        &self,
        kind: KeyKind,
        number: u32,
    ) -> Result<(RecordKey, Vec<u8>, SignedPublicKey), RecordsFailure> {
        let mut random = rand::rngs::OsRng.unwrap_err();
        let pair = kem::KeyPair::generate(kem::KeyType::Kyber1024, &mut random);
        let public_key = pair.public_key.serialize();
        let signature = self.sign(&public_key)?;
        let record =
            KyberPreKeyRecord::new(KyberPreKeyId::from(number), self.now, &pair, &signature);
        let uploaded = SignedPublicKey {
            number,
            public_key: public_key.into_vec(),
            signature,
        };
        Ok((
            RecordKey::Key(self.identity, kind, number),
            record.serialize().map_err(unusable)?,
            uploaded,
        ))
    }

    fn signed(&self, number: u32, made: &mut Generated) -> Result<(), RecordsFailure> {
        let pair = KeyPair::generate(&mut rand::rngs::OsRng.unwrap_err());
        let public_key = pair.public_key.serialize();
        let signature = self.sign(&public_key)?;
        let record =
            SignedPreKeyRecord::new(SignedPreKeyId::from(number), self.now, &pair, &signature);
        let key = RecordKey::Key(self.identity, KeyKind::Signed, number);
        made.records
            .push((key, record.serialize().map_err(unusable)?));
        made.numbers.signed = Some(number);
        made.upload.signed = Some(SignedPublicKey {
            number,
            public_key: public_key.into_vec(),
            signature,
        });
        Ok(())
    }
}

/// Makes the keys that `needs` names, numbered on from `progress`. Nothing is saved here.
///
/// # Errors
/// Fails when our identity or the saved keys cannot be read.
pub fn generate(
    records: &dyn ProtocolRecords,
    identity: OurIdentity,
    needs: Needs,
    progress: &mut UpkeepProgress,
    now: SystemTime,
) -> Result<Generated, RecordsFailure> {
    let keys = records
        .record(RecordKey::Identity(identity))?
        .ok_or(RecordsFailure)?;
    let maker = Maker {
        identity,
        keys: IdentityKeyPair::try_from(keys.as_slice()).map_err(unusable)?,
        now: Timestamp::from_epoch_millis(milliseconds_since_1970(now)),
    };
    let mut made = Generated::default();
    let post_quantum_family = [KeyKind::OneTimePostQuantum, KeyKind::LastResort];
    if needs.one_time {
        let family = [KeyKind::OneTime];
        let mut numbers = Numbers::new(records, identity, &family, &mut progress.last_one_time)?;
        for _ in 0..ONE_TIME_KEYS_PER_UPLOAD {
            maker.one_time(numbers.next(), &mut made)?;
        }
    }
    if needs.one_time_post_quantum || needs.signed {
        let last = &mut progress.last_post_quantum;
        let mut numbers = Numbers::new(records, identity, &post_quantum_family, last)?;
        if needs.one_time_post_quantum {
            for _ in 0..ONE_TIME_KEYS_PER_UPLOAD {
                let kind = KeyKind::OneTimePostQuantum;
                let (key, content, uploaded) = maker.post_quantum(kind, numbers.next())?;
                made.records.push((key, content));
                made.numbers.one_time_post_quantum.push(uploaded.number);
                made.upload.one_time_post_quantum.push(uploaded);
            }
        }
        if needs.signed {
            let (key, content, uploaded) =
                maker.post_quantum(KeyKind::LastResort, numbers.next())?;
            made.records.push((key, content));
            made.numbers.last_resort = Some(uploaded.number);
            made.upload.last_resort = Some(uploaded);
        }
    }
    if needs.signed {
        let family = [KeyKind::Signed];
        let mut numbers = Numbers::new(records, identity, &family, &mut progress.last_signed)?;
        maker.signed(numbers.next(), &mut made)?;
    }
    Ok(made)
}

fn one_time_public(number: u32, content: &[u8]) -> Result<PublicPreKey, RecordsFailure> {
    let record = one_time_record(content).ok_or(RecordsFailure)?;
    let record = PreKeyRecord::deserialize(record).map_err(unusable)?;
    Ok(PublicPreKey {
        number,
        public_key: record.public_key().map_err(unusable)?.serialize().to_vec(),
    })
}

fn post_quantum_public(number: u32, content: &[u8]) -> Result<SignedPublicKey, RecordsFailure> {
    let record = KyberPreKeyRecord::deserialize(content).map_err(unusable)?;
    Ok(SignedPublicKey {
        number,
        public_key: record
            .public_key()
            .map_err(unusable)?
            .serialize()
            .into_vec(),
        signature: record.signature().map_err(unusable)?,
    })
}

fn signed_public(number: u32, content: &[u8]) -> Result<SignedPublicKey, RecordsFailure> {
    let record = SignedPreKeyRecord::deserialize(content).map_err(unusable)?;
    Ok(SignedPublicKey {
        number,
        public_key: record
            .public_key()
            .map_err(unusable)?
            .serialize()
            .into_vec(),
        signature: record.signature().map_err(unusable)?,
    })
}

/// The upload that `numbers` name, made again from the saved records. A one-time key that was used
/// in the meantime is left out. There is none when a signed key is gone, so it must be made anew.
///
/// # Errors
/// Fails when the records cannot be read or are damaged.
pub fn rebuild(
    records: &dyn ProtocolRecords,
    identity: OurIdentity,
    numbers: &KeyNumbers,
) -> Result<Option<KeyUpload>, RecordsFailure> {
    let saved = |kind, number| records.record(RecordKey::Key(identity, kind, number));
    let mut upload = KeyUpload::default();
    for &number in &numbers.one_time {
        if let Some(content) = saved(KeyKind::OneTime, number)? {
            upload.one_time.push(one_time_public(number, &content)?);
        }
    }
    for &number in &numbers.one_time_post_quantum {
        if let Some(content) = saved(KeyKind::OneTimePostQuantum, number)? {
            let public = post_quantum_public(number, &content)?;
            upload.one_time_post_quantum.push(public);
        }
    }
    if let Some(number) = numbers.signed {
        let Some(content) = saved(KeyKind::Signed, number)? else {
            return Ok(None);
        };
        upload.signed = Some(signed_public(number, &content)?);
    }
    if let Some(number) = numbers.last_resort {
        let Some(content) = saved(KeyKind::LastResort, number)? else {
            return Ok(None);
        };
        upload.last_resort = Some(post_quantum_public(number, &content)?);
    }
    Ok(Some(upload))
}

fn made(kind: KeyKind, content: &[u8]) -> Result<SystemTime, RecordsFailure> {
    let milliseconds = match kind {
        KeyKind::OneTime => u64::from_be_bytes(*content.first_chunk().ok_or(RecordsFailure)?),
        KeyKind::Signed => SignedPreKeyRecord::deserialize(content)
            .and_then(|record| record.timestamp())
            .map_err(unusable)?
            .epoch_millis(),
        KeyKind::OneTimePostQuantum | KeyKind::LastResort => {
            KyberPreKeyRecord::deserialize(content)
                .and_then(|record| record.timestamp())
                .map_err(unusable)?
                .epoch_millis()
        }
    };
    Ok(time_at(milliseconds))
}

/// Every saved key of one kind, by number, with the time it was made.
///
/// # Errors
/// Fails when the records cannot be read or are damaged.
pub fn made_at(
    records: &dyn ProtocolRecords,
    identity: OurIdentity,
    kind: KeyKind,
) -> Result<Vec<(u32, SystemTime)>, RecordsFailure> {
    records
        .key_numbers(identity, kind)?
        .into_iter()
        .map(|number| {
            let key = RecordKey::Key(identity, kind, number);
            let content = records.record(key)?.ok_or(RecordsFailure)?;
            Ok((number, made(kind, &content)?))
        })
        .collect()
}

/// The records that are old enough to remove.
///
/// # Errors
/// Fails when the records cannot be read or are damaged.
pub fn outdated(
    records: &dyn ProtocolRecords,
    identity: OurIdentity,
    now: SystemTime,
) -> Result<Vec<RecordKey>, RecordsFailure> {
    const KINDS: [(KeyKind, Retention); 4] = [
        (KeyKind::OneTime, ONE_TIME_KEY_RETENTION),
        (KeyKind::Signed, SIGNED_KEY_RETENTION),
        (KeyKind::OneTimePostQuantum, ONE_TIME_KEY_RETENTION),
        (KeyKind::LastResort, SIGNED_KEY_RETENTION),
    ];
    let mut outdated = Vec::new();
    for (kind, retention) in KINDS {
        let keys = made_at(records, identity, kind)?;
        for number in removable(&keys, retention, now) {
            outdated.push(RecordKey::Key(identity, kind, number));
            if kind == KeyKind::LastResort {
                outdated.push(RecordKey::SeenBaseKeys(identity, number));
            }
        }
    }
    Ok(outdated)
}
