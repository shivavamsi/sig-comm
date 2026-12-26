//! The simulated server's side of our keys: it holds the public halves uploaded to it, counts the
//! one-time keys left and can refuse or lose answers.

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use libsignal_protocol::{
    GenericSignedPreKey, IdentityKeyPair, KeyPair, KyberPreKeyId, KyberPreKeyRecord,
    SignedPreKeyId, SignedPreKeyRecord, Timestamp, kem,
};
use rand::TryRngCore as _;
use sig_comm_core::account::{ProtocolRecord, RecordKind};

use sig_comm_core::group::GroupKey;
use sig_comm_core::key_supply::{
    DeviceBundle, KeyCounts, KeyUpload, PublicPreKey, SignedPublicKey,
};
use sig_comm_core::limits::{SIGNAL_REQUEST_TIME_LIMIT, SUBMISSION_TIME_LIMIT};
use sig_comm_core::link::AccountId;
use sig_comm_core::protocol_records::OurIdentity;
use sig_comm_core::signal_service::{GroupFailure, GroupState, RequestFailure, SignalRequests};
use sig_comm_core::submission::{DeviceLookupFailure, Submission};
use sig_comm_core::submission_answer::SubmissionAnswer;
use tokio::time::sleep;

use super::{Shared, SimulatedSignal, our_identity_keys};

/// The number of the keys made with a link.
const REGISTERED_KEY_NUMBER: u32 = 1;

#[derive(Debug, Default)]
pub(super) struct KeyServer {
    account: KeyUpload,
    phone: KeyUpload,
    failures: VecDeque<RequestFailure>,
    upload_failures: VecDeque<RequestFailure>,
    /// Every request about keys fails in this way while set.
    outage: Option<RequestFailure>,
    loses_next_answer: bool,
    answer_delay: Duration,
    uploads: usize,
    counts_asked: usize,
}

impl KeyServer {
    fn held(&mut self, identity: OurIdentity) -> &mut KeyUpload {
        match identity {
            OurIdentity::Account => &mut self.account,
            OurIdentity::Phone => &mut self.phone,
        }
    }

    /// What adding a device leaves behind: a signed key and a last resort key for each identity,
    /// whose public halves Signal holds from then on. The records keep the private halves.
    pub(super) fn register(&mut self, made: SystemTime) -> Vec<ProtocolRecord> {
        let since_1970 = made
            .duration_since(SystemTime::UNIX_EPOCH)
            .expect("after 1970");
        let made =
            Timestamp::from_epoch_millis(u64::try_from(since_1970.as_millis()).expect("a time"));
        let keys = IdentityKeyPair::try_from(our_identity_keys().as_slice()).expect("our keys");
        let identities = [
            (
                OurIdentity::Account,
                RecordKind::AccountSignedPreKey,
                RecordKind::AccountLastResortKey,
            ),
            (
                OurIdentity::Phone,
                RecordKind::PhoneSignedPreKey,
                RecordKind::PhoneLastResortKey,
            ),
        ];
        let mut records = Vec::new();
        for (identity, signed_kind, last_resort_kind) in identities {
            let mut random = rand::rngs::OsRng.unwrap_err();
            let pair = KeyPair::generate(&mut random);
            let public_key = pair.public_key.serialize().to_vec();
            let signature = keys
                .private_key()
                .calculate_signature(&public_key, &mut random)
                .expect("signed")
                .into_vec();
            let number = REGISTERED_KEY_NUMBER;
            let record =
                SignedPreKeyRecord::new(SignedPreKeyId::from(number), made, &pair, &signature);
            records.push(ProtocolRecord {
                kind: signed_kind,
                id: number,
                content: record.serialize().expect("a record"),
            });
            let signed = SignedPublicKey {
                number,
                public_key,
                signature,
            };

            let pair = kem::KeyPair::generate(kem::KeyType::Kyber1024, &mut random);
            let public_key = pair.public_key.serialize().into_vec();
            let signature = keys
                .private_key()
                .calculate_signature(&public_key, &mut random)
                .expect("signed")
                .into_vec();
            let record =
                KyberPreKeyRecord::new(KyberPreKeyId::from(number), made, &pair, &signature);
            records.push(ProtocolRecord {
                kind: last_resort_kind,
                id: number,
                content: record.serialize().expect("a record"),
            });
            let held = self.held(identity);
            held.signed = Some(signed);
            held.last_resort = Some(SignedPublicKey {
                number,
                public_key,
                signature,
            });
        }
        records
    }

    /// What someone who wants to start a conversation is handed, each one-time key only once.
    pub(super) fn hand_out(&mut self, identity: OurIdentity) -> Option<HandedOut> {
        let held = self.held(identity);
        let signed = held.signed.clone()?;
        let one_time = (!held.one_time.is_empty()).then(|| held.one_time.remove(0));
        let post_quantum = if held.one_time_post_quantum.is_empty() {
            held.last_resort.clone()?
        } else {
            held.one_time_post_quantum.remove(0)
        };
        Some(HandedOut {
            signed,
            one_time,
            post_quantum,
        })
    }

    fn replace(&mut self, identity: OurIdentity, keys: KeyUpload) {
        let held = self.held(identity);
        if !keys.one_time.is_empty() {
            held.one_time = keys.one_time;
        }
        if !keys.one_time_post_quantum.is_empty() {
            held.one_time_post_quantum = keys.one_time_post_quantum;
        }
        held.signed = keys.signed.or_else(|| held.signed.take());
        held.last_resort = keys.last_resort.or_else(|| held.last_resort.take());
        self.uploads += 1;
    }
}

/// The keys of one bundle.
pub(super) struct HandedOut {
    pub(super) signed: SignedPublicKey,
    pub(super) one_time: Option<PublicPreKey>,
    pub(super) post_quantum: SignedPublicKey,
}

/// Requests over one simulated connection.
#[derive(Debug, Clone)]
pub struct SimulatedRequests {
    pub(super) shared: Arc<Shared>,
    session: u64,
}

impl SimulatedRequests {
    pub(super) const fn new(shared: Arc<Shared>, session: u64) -> Self {
        Self { shared, session }
    }

    /// Whether a request reaches the server, waiting as the real adapter would for an answer that
    /// does not come.
    pub(super) async fn is_carried(&self) -> bool {
        let is_silent = self.shared.server().silenced_session == Some(self.session);
        if is_silent {
            sleep(SIGNAL_REQUEST_TIME_LIMIT).await;
        }
        !is_silent && self.shared.is_current(self.session)
    }

    async fn reach(&self) -> Result<(), RequestFailure> {
        if !self.is_carried().await {
            return Err(RequestFailure::Unreachable);
        }
        let mut server = self.shared.server();
        match server
            .keys
            .outage
            .or_else(|| server.keys.failures.pop_front())
        {
            Some(failure) => Err(failure),
            None => Ok(()),
        }
    }
}

impl SignalRequests for SimulatedRequests {
    async fn key_counts(&self, identity: OurIdentity) -> Result<KeyCounts, RequestFailure> {
        let delay = {
            let mut server = self.shared.server();
            server.keys.counts_asked += 1;
            server.keys.answer_delay
        };
        sleep(delay).await;
        self.reach().await?;
        let mut server = self.shared.server();
        let held = server.keys.held(identity);
        let count = |length: usize| u32::try_from(length).unwrap_or(u32::MAX);
        Ok(KeyCounts {
            one_time: count(held.one_time.len()),
            one_time_post_quantum: count(held.one_time_post_quantum.len()),
        })
    }

    async fn upload_keys(
        &self,
        identity: OurIdentity,
        keys: KeyUpload,
    ) -> Result<(), RequestFailure> {
        self.reach().await?;
        let mut server = self.shared.server();
        if let Some(failure) = server.keys.upload_failures.pop_front() {
            return Err(failure);
        }
        server.keys.replace(identity, keys);
        if std::mem::take(&mut server.keys.loses_next_answer) {
            return Err(RequestFailure::Unreachable);
        }
        Ok(())
    }

    async fn device_keys(
        &self,
        account: AccountId,
    ) -> Result<Vec<DeviceBundle>, DeviceLookupFailure> {
        if !self.is_carried().await {
            return Err(DeviceLookupFailure::Unavailable);
        }
        let made = (self.shared.time)();
        self.shared.server().directory.device_keys(account, made)
    }

    async fn group(&self, ours: AccountId, key: GroupKey) -> Result<GroupState, GroupFailure> {
        self.look_up_group(ours, key).await
    }

    async fn submit(&self, submission: Submission) -> SubmissionAnswer {
        if !self.is_carried().await {
            return SubmissionAnswer::InDoubt;
        }
        let (answer, delay) = {
            let mut server = self.shared.server();
            let answer = server.directory.submit(&submission);
            (answer, server.directory.answer_delay)
        };
        sleep(delay).await;
        // An answer is lost with its connection, and is not waited for beyond the limit.
        if delay >= SUBMISSION_TIME_LIMIT || !self.shared.is_current(self.session) {
            return SubmissionAnswer::InDoubt;
        }
        answer
    }
}

impl SimulatedSignal {
    /// The public keys the server holds for one of our identities.
    #[must_use]
    pub fn held_keys(&self, identity: OurIdentity) -> KeyUpload {
        self.shared.server().keys.held(identity).clone()
    }

    /// Others take this many one-time keys of each kind.
    pub fn use_one_time_keys(&self, identity: OurIdentity, count: usize) {
        let mut server = self.shared.server();
        let held = server.keys.held(identity);
        held.one_time.drain(..count.min(held.one_time.len()));
        let post_quantum = count.min(held.one_time_post_quantum.len());
        held.one_time_post_quantum.drain(..post_quantum);
    }

    /// The next request about keys fails in this way and does nothing.
    pub fn fail_next_request(&self, failure: RequestFailure) {
        self.shared.server().keys.failures.push_back(failure);
    }

    /// The next upload fails in this way and changes nothing.
    pub fn fail_next_upload(&self, failure: RequestFailure) {
        self.shared.server().keys.upload_failures.push_back(failure);
    }

    /// Every request about keys fails in this way until this is set to nothing again.
    pub fn fail_key_requests(&self, failure: Option<RequestFailure>) {
        self.shared.server().keys.outage = failure;
    }

    /// Questions about how many keys are left are answered this long after they are asked.
    pub fn delay_key_counts(&self, delay: Duration) {
        self.shared.server().keys.answer_delay = delay;
    }

    /// How often the counts of our one-time keys were asked for.
    #[must_use]
    pub fn key_counts_asked(&self) -> usize {
        self.shared.server().keys.counts_asked
    }

    /// The next upload takes effect, and its answer is lost.
    pub fn lose_next_upload_answer(&self) {
        self.shared.server().keys.loses_next_answer = true;
    }

    /// Uploads accepted so far.
    #[must_use]
    pub fn uploads(&self) -> usize {
        self.shared.server().keys.uploads
    }
}
