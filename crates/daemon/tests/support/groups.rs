//! A group on the simulated service, with members who can really write and read.

use sig_comm_contract::client::ControlClient;
use sig_comm_contract::control::{Answer, Details, Request};
use sig_comm_contract::notification::Health;
use sig_comm_contract::trust::{ContactList, PendingList};
use sig_comm_core::group::{GroupId, GroupKey};
use sig_comm_core::link::AccountId;
use sig_comm_core::protocol_records::OurIdentity;
use sig_comm_signal::simulation::SimulatedContact;
use sig_comm_signal::simulation::messages::Written;

use super::apps::{AGENT, ALEX, App, Receiving, SAM};
use super::{FIRST_ACCOUNT, asks, decide};

/// A member of the group who is no contact.
pub const BLAKE: AccountId = AccountId::from_bytes([0x2b; 16]);
/// Someone who is not in the group to begin with.
pub const DANA: AccountId = AccountId::from_bytes([0x4d; 16]);
pub const KEY: GroupKey = GroupKey::from_bytes([7; 32]);

/// One of many further members, none of whom is anyone named here or this account.
pub fn other_member(number: u8) -> AccountId {
    let mut bytes = [0xee; 16];
    bytes[15] = number;
    AccountId::from_bytes(bytes)
}

/// The agent has alex and the group, the terminal sam.
pub const WITH_CREW: &str = r#"
[apps.agent]
user_id = 502
chats = ["alex", "crew"]

[apps.terminal]
user_id = 503
chats = ["sam"]
"#;

/// Alex, sam and blake are in a group with this account.
pub struct Crew {
    pub receiving: Receiving,
    pub blake: SimulatedContact,
    /// This account's own phone, which reads the copies.
    pub phone: SimulatedContact,
    pub id: GroupId,
}

impl Crew {
    /// The group waits to be approved, because alex has written in it.
    pub fn waiting() -> Self {
        let mut receiving = Receiving::start(WITH_CREW);
        let signal = receiving.signal.clone();
        let mut blake = signal.contact(BLAKE);
        let phone = signal.own_phone(FIRST_ACCOUNT);
        let id = signal.create_group(KEY, "The crew", &[FIRST_ACCOUNT, ALEX, SAM, BLAKE]);
        blake.start_session(FIRST_ACCOUNT, OurIdentity::Account);
        let key = receiving.alex.gives_its_group_key();
        receiving.delivers(&key);
        let mut crew = Self {
            receiving,
            blake,
            phone,
            id,
        };
        crew.alex_writes("before trust");
        crew
    }

    /// Approved as `crew`, assigned to the agent, with every member's key.
    pub fn trusted() -> Self {
        let mut crew = Self::waiting();
        let answer = crew.trust("crew");
        assert!(matches!(answer, Answer::Ok { .. }), "{answer:?}");
        crew.reload();
        // Only now is what a member who is no contact writes looked at.
        crew.blake_gives_key();
        let key = crew.receiving.sam.gives_its_group_key();
        crew.receiving.delivers(&key);
        crew
    }

    pub fn blake_gives_key(&mut self) {
        let key = self.blake.gives_its_group_key();
        self.receiving.delivers(&key);
    }

    pub fn asks(&self, request: &Request) -> (ControlClient, Answer) {
        asks(&self.receiving.base, &self.receiving.host, request)
    }

    /// Lets the apps whose settings name a newly trusted chat have it.
    pub fn reload(&self) {
        let answer = self.accept(&Request::Reload {});
        assert!(matches!(answer, Answer::Ok { .. }), "{answer:?}");
    }

    /// Asks to trust the group and says yes to whatever is shown.
    pub fn trust(&self, alias: &str) -> Answer {
        self.accept(&Request::TrustGroup {
            group_id: self.id.to_string(),
            alias: alias.to_owned(),
        })
    }

    /// Runs a command, saying yes if it asks.
    pub fn accept(&self, request: &Request) -> Answer {
        match self.asks(request) {
            (client, question @ Answer::Confirm { .. }) => decide(client, &question, true),
            (_, answer) => answer,
        }
    }

    fn result(&self, request: &Request) -> Details {
        match self.asks(request).1 {
            Answer::Ok { result } => result,
            other => panic!("no result: {other:?}"),
        }
    }

    pub fn list(&self) -> ContactList {
        ContactList::from_value(self.result(&Request::List {})).expect("a list")
    }

    pub fn pending(&self) -> PendingList {
        PendingList::from_value(self.result(&Request::Pending {})).expect("a list")
    }

    pub fn alex_writes(&mut self, text: &str) {
        let envelope = self.receiving.alex.writes_in_group(&in_crew(text));
        self.receiving.delivers(&envelope);
    }

    pub fn blake_writes(&mut self, text: &str) {
        let envelope = self.blake.writes_in_group(&in_crew(text));
        self.receiving.delivers(&envelope);
    }

    pub fn agent(&self) -> App {
        self.receiving.introduced(AGENT, "agent", None)
    }

    /// The agent's connection, past its replay, and its scope.
    pub fn sending_agent(&self) -> (App, String) {
        let mut agent = self.receiving.connect(AGENT);
        let scope = agent.introduce("agent").scope_id;
        agent.replayed();
        (agent, scope)
    }

    pub fn health(&self) -> Health {
        let mut agent = self.agent();
        agent.health().health
    }
}

pub fn in_crew(text: &str) -> Written {
    Written::text(text).in_group(KEY, 0)
}
