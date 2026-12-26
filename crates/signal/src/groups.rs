//! Signal's group service: the credential that lets this account read a group, and what the
//! service says about one. libsignal has the cryptography. Signal's servers set the requests.

pub(crate) mod storage;

use std::fmt::Write as _;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, SystemTime};

use base64::Engine;
use base64::alphabet::STANDARD;
use base64::engine::{DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig};
use libsignal_protocol::{Aci, Pni, ServiceId};
use prost::Message as _;
use rand::TryRngCore as _;
use serde_json::Value;
use sig_comm_core::group::{GroupId, GroupKey, Member, Membership};
use sig_comm_core::limits::MAXIMUM_GROUP_MEMBERS;
use sig_comm_core::link::AccountId;
use sig_comm_core::signal_service::{GroupFailure, GroupState};
use zkgroup::auth::AuthCredentialWithPniResponse;
use zkgroup::groups::{GroupMasterKey, GroupSecretParams, UuidCiphertext};
use zkgroup::{ServerPublicParams, Timestamp};

use crate::proto::groups as definitions;
use crate::register_device::UNNAMED_DELAY_SECONDS;

/// The key Signal's group and credential services prove themselves with, as Signal's apps carry
/// it. From `config/production.json` of Signal Desktop.
const PRODUCTION_SERVER_PARAMS: &str = "\
    AMhf5ywVwITZMsff/eCyudZx9JDmkkkbV6PInzG4p8x3VqVJSFiMvnvlEKWuRob/1eaIetR31IYeAbm0NdOuHH8Q\
    i+Rexi1wLlpzIo1gstHWBfZzy1+qHRV5A4TqPp15YzBPm0WSggW6PbSn+F4lf57VCnHF7p8SvzAA2ZZJPYJURt8X\
    7bbg+H3i+PEjH9DXItNEqs2sNcug37xZQDLm7X36nOoGPs54XsEGzPdEV+itQNGUFEjY6X9Uv+Acuks7NpyGvCoK\
    xGwgKgE5XyJ+nNKlyHHOLb6N1NuHyBrZrgtY/JYJHRooo5CEqYKBqdFnmbTVGEkCvJKxLnjwKWf+fEPoWeQFj5Ob\
    DjcKMZf2Jm2Ae69x+ikU5gBXsRmoF94GXTLfN0/vLt98KDPnxwAQL9j5V1jGOY8jQl6MLxEs56cwXN0dqCnImzVH\
    3TZT1cJ8SW1BRX6qIVxEzjsSGx3yxF3suAilPMqGRp4ffyopjMD1JXiKR2RwLKzizUe5e8XyGOy9fplzhw3jVzTR\
    yUZTRSZKkMLWcQ/gv0E4aONNqs4P+NameAZYOD12qRkxosQQP5uux6B2nRyZ7sAV54DgFyLiRcq1FvwKw2EPQdk4\
    HDoePrO/RNUbyNddnM/mMgj4FW65xCoT1LmjrIjsv/Ggdlx46ueczhMgtBunx1/w8k8V+l8LVZ8gAT6wkU5J+DPQ\
    alQguMg12Jzug3q4TbdHiGCmD9EunCwOmsLuLJkz6EcSYXtrlDEnAM+hicw7iergYLLlMXpfTdGxJCWJmP4zqUFe\
    TTmsmhsjGBt7NiEB/9pFFEB3pSbf4iiUukw63Eo8Aqnf4iwob6X1QviCWuc8t0LUlT9vALgh/f2DPVOOmR0RW6bg\
    Rvc7DSF20V/omg+YBw==";

const SECONDS_PER_DAY: u64 = 86_400;
/// Signal gives credentials for at most this many days after today.
const DAYS_AHEAD: u64 = 6;
/// A title is at most this long when it is shown.
const MAXIMUM_TITLE_CHARACTERS: usize = 128;
const ADMINISTRATOR: i32 = definitions::member::Role::Administrator as i32;
/// Signal's server pads some of its values and not others.
const BASE64: GeneralPurpose = GeneralPurpose::new(
    &STANDARD,
    GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::Indifferent),
);

/// The request the group service gets, sent to a local server that trusts `root_certificate`, or
/// with nothing, verified as for Signal's service.
#[cfg(feature = "simulation")]
pub async fn request_group_at(
    address: std::net::SocketAddr,
    root_certificate: Option<Vec<u8>>,
    authorization: &str,
) -> Result<(u16, Option<Duration>, Vec<u8>), GroupFailure> {
    use libsignal_net::infra::certs::RootCertificates;

    let roots = root_certificate.map_or(libsignal_net::certs::SIGNAL_ROOT_CERTIFICATES, |der| {
        RootCertificates::FromDer(der.into())
    });
    let port = std::num::NonZeroU16::new(address.port()).ok_or(GroupFailure::Unreachable)?;
    storage::request(std::iter::once(address.ip()), port, roots, authorization)
        .await
        .map(|reply| (reply.status, reply.retry_after, reply.body))
}

/// What a request got back.
pub(crate) struct Reply {
    pub(crate) status: u16,
    pub(crate) retry_after: Option<Duration>,
    pub(crate) body: Vec<u8>,
}

/// The two places a lookup asks: the account's connection for a credential, and the group service
/// for the group.
pub(crate) trait GroupService {
    fn credentials(&self, path: String)
    -> impl Future<Output = Result<Reply, GroupFailure>> + Send;

    fn group(
        &self,
        authorization: String,
    ) -> impl Future<Output = Result<Reply, GroupFailure>> + Send;
}

/// The credential of one day, with the phone number identity it was made for.
#[derive(Clone)]
struct Daily {
    day: u64,
    phone_identity: AccountId,
    response: Vec<u8>,
}

/// Credentials for the next days, kept so that not every lookup asks for them.
#[derive(Default)]
pub(crate) struct CredentialCache(Mutex<Vec<(AccountId, Daily)>>);

impl CredentialCache {
    fn of(&self, ours: AccountId, day: u64) -> Option<Daily> {
        let held = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        held.iter()
            .find(|(account, daily)| *account == ours && daily.day == day)
            .map(|(_, daily)| daily.clone())
    }

    fn keep(&self, ours: AccountId, days: Vec<Daily>) {
        let mut held = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        *held = days.into_iter().map(|daily| (ours, daily)).collect();
    }

    fn forget(&self) {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();
    }
}

/// The public parameters of Signal's production service.
///
/// # Panics
/// Never: the built-in value is checked by a test.
pub(crate) fn production_params() -> ServerPublicParams {
    let bytes = BASE64
        .decode(PRODUCTION_SERVER_PARAMS)
        .expect("built in and tested");
    zkgroup::deserialize(&bytes).expect("built in and tested")
}

fn secret_params(key: GroupKey) -> GroupSecretParams {
    GroupSecretParams::derive_from_master_key(GroupMasterKey::new(*key.bytes()))
}

/// Signal's permanent identifier of the group that `key` belongs to.
#[must_use]
pub fn group_id(key: GroupKey) -> GroupId {
    GroupId::from_bytes(secret_params(key).get_group_identifier())
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().fold(String::new(), |mut text, byte| {
        // Writing into a string cannot fail.
        let _written = write!(text, "{byte:02x}");
        text
    })
}

fn status_failure(status: u16, delay: Option<Duration>) -> GroupFailure {
    match status {
        403 => GroupFailure::NotAMember,
        404 => GroupFailure::NoSuchGroup,
        429 => GroupFailure::DelayRequested(
            delay.unwrap_or(Duration::from_secs(UNNAMED_DELAY_SECONDS)),
        ),
        400..=499 => GroupFailure::Refused,
        _ => GroupFailure::Unreachable,
    }
}

fn credentials_path(today: u64) -> String {
    let last = today.saturating_add(DAYS_AHEAD * SECONDS_PER_DAY);
    format!("/v1/certificate/auth/group?redemptionStartSeconds={today}&redemptionEndSeconds={last}")
}

fn credentials_in(body: &[u8]) -> Option<Vec<Daily>> {
    let body: Value = serde_json::from_slice(body).ok()?;
    let phone_identity = AccountId::parse(body["pni"].as_str()?)?;
    body["credentials"]
        .as_array()?
        .iter()
        .map(|entry| {
            Some(Daily {
                day: entry["redemptionTime"].as_u64()?,
                phone_identity,
                response: BASE64.decode(entry["credential"].as_str()?).ok()?,
            })
        })
        .collect()
}

/// The HTTP Basic value the group service takes: the group's public parameters and a proof, made
/// from the credential, that shows membership without naming the account.
fn authorization(
    params: &ServerPublicParams,
    secret: &GroupSecretParams,
    ours: AccountId,
    daily: &Daily,
) -> Option<String> {
    let credential = AuthCredentialWithPniResponse::new(&daily.response)
        .ok()?
        .receive(
            params,
            Aci::from_uuid_bytes(*ours.bytes()),
            Pni::from_uuid_bytes(*daily.phone_identity.bytes()),
            Timestamp::from_epoch_seconds(daily.day),
        )
        .ok()?;
    let mut randomness = [0; 32];
    rand::rngs::OsRng.try_fill_bytes(&mut randomness).ok()?;
    let presentation = credential.present(params, secret, randomness);
    let user = hex(&zkgroup::serialize(&secret.get_public_params()));
    let password = hex(&zkgroup::serialize(&presentation));
    let pair = BASE64.encode(format!("{user}:{password}"));
    Some(format!("Basic {pair}"))
}

/// What a member encrypted for the others. Nothing when it cannot be read.
fn attribute(
    secret: &GroupSecretParams,
    ciphertext: &[u8],
) -> Option<definitions::GroupAttributeBlob> {
    let plaintext = secret.decrypt_blob_with_padding(ciphertext).ok()?;
    definitions::GroupAttributeBlob::decode(plaintext.as_slice()).ok()
}

/// A title that cannot be read is left empty: nothing depends on it.
fn title(secret: &GroupSecretParams, ciphertext: &[u8]) -> String {
    match attribute(secret, ciphertext).and_then(|blob| blob.content) {
        Some(definitions::group_attribute_blob::Content::Title(title)) => {
            title.chars().take(MAXIMUM_TITLE_CHARACTERS).collect()
        }
        _ => String::new(),
    }
}

/// A timer that cannot be read is not taken for none.
fn timer_seconds(secret: &GroupSecretParams, ciphertext: &[u8]) -> Option<u32> {
    use definitions::group_attribute_blob::Content;

    if ciphertext.is_empty() {
        return Some(0);
    }
    match attribute(secret, ciphertext)?.content {
        Some(Content::DisappearingMessagesDuration(seconds)) => Some(seconds),
        // Official apps write the number whenever they write anything, also for no timer.
        _ => None,
    }
}

fn member(secret: &GroupSecretParams, member: &definitions::Member) -> Option<Member> {
    let ciphertext: UuidCiphertext = zkgroup::deserialize(&member.user_id).ok()?;
    let ServiceId::Aci(account) = secret.decrypt_service_id(ciphertext).ok()? else {
        return None;
    };
    let account = ServiceId::from(account).raw_uuid();
    Some(Member {
        account: AccountId::from_bytes(account.into_bytes()),
        is_administrator: member.role == ADMINISTRATOR,
        joined_at: member.joined_at_version,
    })
}

/// Nothing is returned unless the answer is about the group of `secret` and all of it that
/// matters can be read.
fn group_in(body: &[u8], secret: &GroupSecretParams) -> Option<GroupState> {
    let group = definitions::GroupResponse::decode(body).ok()?.group?;
    if group.public_key != zkgroup::serialize(&secret.get_public_params()) {
        return None;
    }
    // One more than are allowed shows that there are too many.
    let members = group
        .members
        .iter()
        .take(MAXIMUM_GROUP_MEMBERS + 1)
        .map(|entry| member(secret, entry))
        .collect::<Option<Vec<_>>>()?;
    Some(GroupState {
        title: title(secret, &group.title),
        membership: Membership {
            version: group.version,
            timer_seconds: timer_seconds(secret, &group.disappearing_messages_timer)?,
            members,
        },
        has_ended: group.terminated,
    })
}

async fn daily_credential(
    service: &impl GroupService,
    cache: &CredentialCache,
    ours: AccountId,
    today: u64,
) -> Result<Daily, GroupFailure> {
    if let Some(daily) = cache.of(ours, today) {
        return Ok(daily);
    }
    let reply = service.credentials(credentials_path(today)).await?;
    if reply.status != 200 {
        return Err(match status_failure(reply.status, reply.retry_after) {
            // Neither says anything about a group.
            GroupFailure::NotAMember | GroupFailure::NoSuchGroup => GroupFailure::Refused,
            failure => failure,
        });
    }
    let days = credentials_in(&reply.body).ok_or(GroupFailure::BadAnswer)?;
    let daily = days.iter().find(|daily| daily.day == today).cloned();
    cache.keep(ours, days);
    daily.ok_or(GroupFailure::BadAnswer)
}

/// Asks who is in the group of `key` at `now`.
pub(crate) async fn look_up(
    service: &impl GroupService,
    params: &ServerPublicParams,
    cache: &CredentialCache,
    ours: AccountId,
    key: GroupKey,
    now: SystemTime,
) -> Result<GroupState, GroupFailure> {
    let since_1970 = now
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let today = since_1970 - since_1970 % SECONDS_PER_DAY;
    let daily = daily_credential(service, cache, ours, today).await?;
    let secret = secret_params(key);
    let Some(authorization) = authorization(params, &secret, ours, &daily) else {
        cache.forget();
        return Err(GroupFailure::BadAnswer);
    };
    let reply = service.group(authorization).await?;
    match reply.status {
        200 => group_in(&reply.body, &secret).ok_or(GroupFailure::BadAnswer),
        status => {
            // The service did not take the credential, so the next lookup gets a new one.
            if status == 401 {
                cache.forget();
            }
            Err(status_failure(status, reply.retry_after))
        }
    }
}

#[cfg(test)]
mod tests {
    use std::future::ready;
    use std::time::{Duration, SystemTime};

    use base64::Engine;
    use libsignal_protocol::Aci;
    use prost::Message as _;
    use sig_comm_core::group::GroupKey;
    use sig_comm_core::link::AccountId;
    use sig_comm_core::signal_service::GroupFailure;
    use zkgroup::groups::GroupSecretParams;

    use super::{CredentialCache, GroupService, Reply, definitions};

    const OURS: AccountId = AccountId::from_bytes([0x0a; 16]);
    const TEAM: GroupKey = GroupKey::from_bytes([0x77; 32]);
    const TODAY: u64 = 20_000 * super::SECONDS_PER_DAY;

    /// Gives `self` for a credential, and no answer about any group.
    struct Credentials(String);

    impl GroupService for Credentials {
        fn credentials(
            &self,
            _path: String,
        ) -> impl Future<Output = Result<Reply, GroupFailure>> + Send {
            ready(Ok(Reply {
                status: 200,
                retry_after: None,
                body: self.0.clone().into_bytes(),
            }))
        }

        fn group(
            &self,
            _authorization: String,
        ) -> impl Future<Output = Result<Reply, GroupFailure>> + Send {
            ready(Err(GroupFailure::Unreachable))
        }
    }

    #[tokio::test]
    async fn a_credential_that_is_garbled_or_for_another_day_is_not_used() {
        let entry = |day: u64, credential: &str| {
            format!(
                r#"{{"pni":"0b0b0b0b-0b0b-0b0b-0b0b-0b0b0b0b0b0b","credentials":[{{"redemptionTime":{day},"credential":"{credential}"}}]}}"#
            )
        };
        let answers = [
            "not json".to_owned(),
            "{}".to_owned(),
            entry(TODAY, "not base64!"),
            entry(TODAY - super::SECONDS_PER_DAY, "AAAA"),
            // A version of the credential that libsignal does not know.
            entry(TODAY, "/////////w=="),
        ];
        let params = super::production_params();
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(TODAY + 60);
        for answer in answers {
            let service = Credentials(answer.clone());
            let cache = CredentialCache::default();

            let outcome = super::look_up(&service, &params, &cache, OURS, TEAM, now).await;

            assert_eq!(outcome, Err(GroupFailure::BadAnswer), "{answer}");
        }
    }

    #[test]
    fn an_answer_about_another_group_or_only_partly_readable_is_not_taken() {
        let secret = super::secret_params(TEAM);
        let other = super::secret_params(GroupKey::from_bytes([0x88; 32]));
        let public = |secret: &GroupSecretParams| zkgroup::serialize(&secret.get_public_params());
        let member = |secret: &GroupSecretParams| definitions::Member {
            user_id: zkgroup::serialize(
                &secret.encrypt_service_id(Aci::from_uuid_bytes(*OURS.bytes()).into()),
            ),
            ..definitions::Member::default()
        };
        let read = |group: definitions::Group| {
            let response = definitions::GroupResponse {
                group: Some(group),
                ..definitions::GroupResponse::default()
            };
            super::group_in(&response.encode_to_vec(), &secret)
        };
        let good = definitions::Group {
            public_key: public(&secret),
            members: vec![member(&secret)],
            ..definitions::Group::default()
        };
        assert!(read(good.clone()).is_some());

        let another = definitions::Group {
            public_key: public(&other),
            ..good.clone()
        };
        assert_eq!(read(another), None);
        // A member who cannot be read is not left out of the list.
        let hidden_member = definitions::Group {
            members: vec![member(&secret), member(&other)],
            ..good.clone()
        };
        assert_eq!(read(hidden_member), None);
        // A timer that cannot be read is not taken for none.
        let hidden_timer = definitions::Group {
            disappearing_messages_timer: vec![1, 2, 3],
            ..good.clone()
        };
        assert_eq!(read(hidden_timer), None);
        // Nor is one that decrypts to nothing this version knows.
        let unknown_timer = definitions::Group {
            disappearing_messages_timer: secret.encrypt_blob_with_padding([1; 32], &[], 0),
            ..good
        };
        assert_eq!(read(unknown_timer), None);
        assert_eq!(super::group_in(b"no group", &secret), None);
    }

    #[test]
    fn the_built_in_server_parameters_can_be_read_and_are_complete() {
        let parameters = super::production_params();
        let written = zkgroup::serialize(&parameters);
        let bytes = super::BASE64
            .decode(super::PRODUCTION_SERVER_PARAMS)
            .expect("base64");

        assert_eq!(written, bytes);
    }
}
