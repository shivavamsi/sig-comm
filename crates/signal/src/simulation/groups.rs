//! The simulated group service. It issues credentials as Signal's server does, checks the proof a
//! request carries with zkgroup's server side and answers with the group encrypted as its members
//! would have left it. The real adapter's code reads all of it.

use std::collections::{BTreeMap, VecDeque};
use std::future::ready;
use std::time::{Duration, SystemTime};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use libsignal_protocol::{Aci, Pni, ServiceId};
use prost::Message as _;
use rand::Rng as _;
use serde_json::json;
use sig_comm_core::group::{GroupId, GroupKey};
use sig_comm_core::limits::GROUP_ANSWER_TIME_LIMIT;
use sig_comm_core::link::AccountId;
use sig_comm_core::signal_service::{GroupFailure, GroupState};
use tokio::time::{sleep, timeout};
use zkgroup::auth::{AnyAuthCredentialPresentation, AuthCredentialWithPniZkcResponse};
use zkgroup::groups::{GroupMasterKey, GroupPublicParams, GroupSecretParams};
use zkgroup::{ServerPublicParams, ServerSecretParams, Timestamp};

use crate::groups::{self, CredentialCache, GroupService, Reply, group_id};
use crate::proto::groups as definitions;

use super::{SimulatedRequests, SimulatedSignal};

#[derive(Debug, Clone, Copy)]
struct Member {
    account: AccountId,
    is_administrator: bool,
    joined_at: u32,
}

#[derive(Debug)]
struct Group {
    key: GroupKey,
    title: String,
    version: u32,
    timer_seconds: u32,
    members: Vec<Member>,
    invited: Vec<AccountId>,
    has_ended: bool,
}

pub(super) struct GroupServer {
    secret: ServerSecretParams,
    pub(super) cache: CredentialCache,
    groups: BTreeMap<GroupId, Group>,
    failures: VecDeque<GroupFailure>,
    outage: Option<GroupFailure>,
    delay: Duration,
    lookups: usize,
}

impl std::fmt::Debug for GroupServer {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("GroupServer")
            .field("groups", &self.groups.len())
            .finish_non_exhaustive()
    }
}

impl Default for GroupServer {
    fn default() -> Self {
        Self {
            secret: ServerSecretParams::generate([0x5e; 32]),
            cache: CredentialCache::default(),
            groups: BTreeMap::new(),
            failures: VecDeque::new(),
            outage: None,
            delay: Duration::ZERO,
            lookups: 0,
        }
    }
}

fn secret_of(key: GroupKey) -> GroupSecretParams {
    GroupSecretParams::derive_from_master_key(GroupMasterKey::new(*key.bytes()))
}

fn service_id(account: AccountId) -> ServiceId {
    Aci::from_uuid_bytes(*account.bytes()).into()
}

/// As members encrypt what only they may read.
fn blob(
    secret: &GroupSecretParams,
    content: definitions::group_attribute_blob::Content,
) -> Vec<u8> {
    let attribute = definitions::GroupAttributeBlob {
        content: Some(content),
    };
    secret.encrypt_blob_with_padding(rand::rng().random(), &attribute.encode_to_vec(), 0)
}

impl Group {
    /// Every change gives the group a new revision, and a joiner is marked with it.
    fn changed(&mut self) -> u32 {
        self.version += 1;
        self.version
    }

    fn encrypted(&self) -> definitions::Group {
        use definitions::group_attribute_blob::Content;

        let secret = secret_of(self.key);
        let user_id = |account| zkgroup::serialize(&secret.encrypt_service_id(service_id(account)));
        let member = |member: &Member| definitions::Member {
            user_id: user_id(member.account),
            role: if member.is_administrator {
                definitions::member::Role::Administrator.into()
            } else {
                definitions::member::Role::Default.into()
            },
            joined_at_version: member.joined_at,
            ..definitions::Member::default()
        };
        let invited = |account: &AccountId| definitions::MemberPendingProfileKey {
            member: Some(definitions::Member {
                user_id: user_id(*account),
                ..definitions::Member::default()
            }),
            ..definitions::MemberPendingProfileKey::default()
        };
        let timer = Content::DisappearingMessagesDuration(self.timer_seconds);
        definitions::Group {
            public_key: zkgroup::serialize(&secret.get_public_params()),
            title: blob(&secret, Content::Title(self.title.clone())),
            disappearing_messages_timer: blob(&secret, timer),
            version: self.version,
            members: self.members.iter().map(member).collect(),
            members_pending_profile_key: self.invited.iter().map(invited).collect(),
            terminated: self.has_ended,
            ..definitions::Group::default()
        }
    }
}

fn reply(status: u16, body: Vec<u8>) -> Reply {
    Reply {
        status,
        retry_after: None,
        body,
    }
}

/// The number behind `name=` in the path of a request.
fn queried(path: &str, name: &str) -> Option<u64> {
    let rest = path.split_once(&format!("{name}="))?.1;
    rest.split('&').next()?.parse().ok()
}

fn unhex(text: &str) -> Option<Vec<u8>> {
    (0..text.len())
        .step_by(2)
        .map(|start| u8::from_str_radix(text.get(start..start + 2)?, 16).ok())
        .collect()
}

fn proof_in(authorization: &str) -> Option<(GroupPublicParams, AnyAuthCredentialPresentation)> {
    let pair = STANDARD
        .decode(authorization.strip_prefix("Basic ")?)
        .ok()?;
    let pair = String::from_utf8(pair).ok()?;
    let (user, password) = pair.split_once(':')?;
    let public = zkgroup::deserialize(&unhex(user)?).ok()?;
    let presentation = AnyAuthCredentialPresentation::new(&unhex(password)?).ok()?;
    Some((public, presentation))
}

impl SimulatedRequests {
    /// The account that opened the connection, which credentials are issued for.
    fn account(&self) -> Option<AccountId> {
        let server = self.shared.server();
        server.directory.sender.map(|(account, _device)| account)
    }

    fn server_params(&self) -> ServerPublicParams {
        self.shared.server().groups.secret.get_public_params()
    }

    pub(super) async fn look_up_group(
        &self,
        ours: AccountId,
        key: GroupKey,
    ) -> Result<GroupState, GroupFailure> {
        let delay = {
            let mut server = self.shared.server();
            server.groups.lookups += 1;
            server.groups.delay
        };
        let lookup = async {
            sleep(delay).await;
            if !self.is_carried().await {
                return Err(GroupFailure::Unreachable);
            }
            let failure = {
                let mut server = self.shared.server();
                server
                    .groups
                    .outage
                    .or_else(|| server.groups.failures.pop_front())
            };
            if let Some(failure) = failure {
                return Err(failure);
            }
            let params = self.server_params();
            // The cache is taken out so that no lock is held while the service is asked.
            let cache = std::mem::take(&mut self.shared.server().groups.cache);
            let now = (self.shared.time)();
            let outcome = groups::look_up(self, &params, &cache, ours, key, now).await;
            self.shared.server().groups.cache = cache;
            outcome
        };
        timeout(GROUP_ANSWER_TIME_LIMIT, lookup)
            .await
            .unwrap_or(Err(GroupFailure::Unreachable))
    }
}

impl GroupService for SimulatedRequests {
    fn credentials(&self, path: String) -> impl Future<Output = Result<Reply, GroupFailure>> {
        ready(self.issue(&path))
    }

    fn group(&self, authorization: String) -> impl Future<Output = Result<Reply, GroupFailure>> {
        ready(Ok(self.answer(&authorization)))
    }
}

/// The simulated server's two answers.
impl SimulatedRequests {
    fn issue(&self, path: &str) -> Result<Reply, GroupFailure> {
        let account = self.account().ok_or(GroupFailure::Unreachable)?;
        let (Some(first), Some(last)) = (
            queried(path, "redemptionStartSeconds"),
            queried(path, "redemptionEndSeconds"),
        ) else {
            return Ok(reply(400, Vec::new()));
        };
        let server = self.shared.server();
        let credentials: Vec<_> = (first..=last)
            .step_by(86_400)
            .map(|day| {
                let response = AuthCredentialWithPniZkcResponse::issue_credential(
                    Aci::from_uuid_bytes(*account.bytes()),
                    Pni::from_uuid_bytes(*account.bytes()),
                    Timestamp::from_epoch_seconds(day),
                    &server.groups.secret,
                    rand::rng().random(),
                );
                json!({
                    "credential": STANDARD.encode(zkgroup::serialize(&response)),
                    "redemptionTime": day,
                })
            })
            .collect();
        let body = json!({"credentials": credentials, "pni": account.to_string()});
        Ok(reply(200, body.to_string().into_bytes()))
    }

    fn answer(&self, authorization: &str) -> Reply {
        let now = (self.shared.time)()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap_or_default();
        let server = self.shared.server();
        let proof = proof_in(authorization).filter(|(public, presentation)| {
            server
                .groups
                .secret
                .verify_auth_credential_presentation(
                    *public,
                    presentation,
                    Timestamp::from_epoch_seconds(now.as_secs()),
                )
                .is_ok()
        });
        let Some((public, presentation)) = proof else {
            return reply(401, Vec::new());
        };
        let id = GroupId::from_bytes(public.get_group_identifier());
        let Some(group) = server.groups.groups.get(&id) else {
            return reply(404, Vec::new());
        };
        let secret = secret_of(group.key);
        let asker = zkgroup::serialize(&presentation.get_aci_ciphertext());
        let is_in_it = group
            .members
            .iter()
            .map(|member| member.account)
            .chain(group.invited.iter().copied())
            .any(|account| {
                zkgroup::serialize(&secret.encrypt_service_id(service_id(account))) == asker
            });
        if !is_in_it {
            return reply(403, Vec::new());
        }
        let answer = definitions::GroupResponse {
            group: Some(group.encrypted()),
            ..definitions::GroupResponse::default()
        };
        reply(200, answer.encode_to_vec())
    }
}

/// What a test does to groups, in the place of their members.
impl SimulatedSignal {
    /// A group with these members, the first of which administers it.
    #[must_use]
    pub fn create_group(&self, key: GroupKey, title: &str, members: &[AccountId]) -> GroupId {
        let id = group_id(key);
        let members = members
            .iter()
            .enumerate()
            .map(|(place, account)| Member {
                account: *account,
                is_administrator: place == 0,
                joined_at: 0,
            })
            .collect();
        let group = Group {
            key,
            title: title.to_owned(),
            version: 0,
            timer_seconds: 0,
            members,
            invited: Vec::new(),
            has_ended: false,
        };
        self.shared.server().groups.groups.insert(id, group);
        id
    }

    fn change_group(&self, id: GroupId, change: impl FnOnce(&mut Group)) {
        let mut server = self.shared.server();
        if let Some(group) = server.groups.groups.get_mut(&id) {
            change(group);
        }
    }

    pub fn add_to_group(&self, id: GroupId, account: AccountId) {
        self.change_group(id, |group| {
            let joined_at = group.changed();
            group.invited.retain(|invited| *invited != account);
            group.members.push(Member {
                account,
                is_administrator: false,
                joined_at,
            });
        });
    }

    pub fn invite_to_group(&self, id: GroupId, account: AccountId) {
        self.change_group(id, |group| {
            group.changed();
            group.invited.push(account);
        });
    }

    pub fn remove_from_group(&self, id: GroupId, account: AccountId) {
        self.change_group(id, |group| {
            group.changed();
            group.members.retain(|member| member.account != account);
        });
    }

    /// Changes the title, which raises the revision and nothing else.
    pub fn retitle_group(&self, id: GroupId, title: &str) {
        self.change_group(id, |group| {
            group.changed();
            title.clone_into(&mut group.title);
        });
    }

    pub fn set_group_timer(&self, id: GroupId, seconds: u32) {
        self.change_group(id, |group| {
            group.changed();
            group.timer_seconds = seconds;
        });
    }

    pub fn end_group(&self, id: GroupId) {
        self.change_group(id, |group| {
            group.changed();
            group.has_ended = true;
        });
    }

    /// The next lookup of any group fails in this way.
    pub fn fail_next_group_lookup(&self, failure: GroupFailure) {
        self.shared.server().groups.failures.push_back(failure);
    }

    /// Every lookup fails in this way until this is set to nothing again.
    pub fn fail_group_lookups(&self, failure: Option<GroupFailure>) {
        self.shared.server().groups.outage = failure;
    }

    pub fn delay_group_lookups(&self, delay: Duration) {
        self.shared.server().groups.delay = delay;
    }

    #[must_use]
    pub fn group_lookups(&self) -> usize {
        self.shared.server().groups.lookups
    }
}
