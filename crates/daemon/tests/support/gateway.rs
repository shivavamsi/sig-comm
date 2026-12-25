//! A linked daemon with approved contacts on the simulated Signal, for tests of what is sent and
//! received.

use std::time::Duration;

use sig_comm_contract::trust::ContactEntry;
use sig_comm_core::chat_timer::ChatTimer;
use sig_comm_core::link::{AccountId, LinkNumber};
use sig_comm_core::name::Name;
use sig_comm_core::protocol_records::OurIdentity;
use sig_comm_core::send_permission::SendRefusal;
use sig_comm_core::send_state::{SendId, SendResult};
use sig_comm_core::signal_service::SignalService;
use sig_comm_core::submission_answer::SubmissionAnswer;
use sig_comm_core::trust::{ApprovalId, Contact, Identity};
use sig_comm_daemon::state::{
    SendCommand, SendStep, StateCommand, TrustCommand, TrustDenial, check_send_accounts,
};
use sig_comm_signal::simulation::messages::Written;
use sig_comm_signal::simulation::{SimulatedContact, SimulatedSignal};
use sig_comm_store::Store;
use tokio::sync::oneshot;

use super::connection::{Computer, ConnectionDaemon, within};
use super::{FIRST_ACCOUNT, app_with_alex_and};

pub const ALEX: AccountId = AccountId::from_bytes([0x1a; 16]);
pub const BLAKE: AccountId = AccountId::from_bytes([0x2b; 16]);
pub const APPROVAL: ApprovalId = ApprovalId::from_bytes([0x3c; 16]);
/// Long enough for the daemon to act on anything that is due.
pub const A_WHILE: Duration = Duration::from_secs(30);

pub fn link_of(store: &Store) -> LinkNumber {
    store.link().expect("read").expect("linked").number
}

pub fn save_timer(store: &mut Store, chat: AccountId) {
    let timer = ChatTimer {
        seconds: 0,
        version: 1,
    };
    store
        .attempt(link_of(store), |change| change.save_chat_timer(chat, timer))
        .expect("saved")
        .expect("saved");
}

/// A linked daemon that has uploaded its keys, and Alex, a contact.
pub struct Gateway {
    pub computer: Computer,
    pub daemon: Option<ConnectionDaemon>,
    pub alex: SimulatedContact,
    /// The account's own phone, which gets the copies of what is sent.
    pub phone: SimulatedContact,
}

impl Gateway {
    /// Alex is approved. Nothing has been said, so the chat's timer is not known.
    pub async fn quiet() -> Self {
        let computer = Computer::unlinked();
        let mut code = computer.signal.offer_link().await.expect("a code");
        computer.signal.phone_scans(FIRST_ACCOUNT, "+14155550123");
        let scan = sig_comm_core::signal_service::LinkCode::scanned(&mut code)
            .await
            .expect("scanned");
        let link = computer.signal.register(scan).await.expect("registered");
        computer
            .base
            .store()
            .activate(&link, computer.clock.true_time())
            .expect("linked");
        let alex = computer.signal.contact(ALEX);
        let phone = computer.signal.own_phone(FIRST_ACCOUNT);
        let mut store = computer.base.store();
        let contact = Contact {
            approval: APPROVAL,
            account: ALEX,
            name: Name::parse("alex").expect("a name"),
            identity: alex.identity(),
        };
        store.approve(link_of(&store), &contact).expect("approved");
        drop(store);
        let mut gateway = Self {
            computer,
            daemon: None,
            alex,
            phone,
        };
        gateway.start().await;
        gateway
    }

    /// Alex has written, so there is a session with Alex and the chat's timer is known.
    pub async fn new() -> Self {
        let mut gateway = Self::quiet().await;
        gateway
            .alex
            .start_session(FIRST_ACCOUNT, OurIdentity::Account);
        gateway.alex_writes(&Written::text("hello there")).await;
        gateway
    }

    /// The chat's timer is known, as the phone's copy of a sent message shows it, and there is no
    /// session yet.
    pub async fn never_written() -> Self {
        let mut gateway = Self::quiet().await;
        save_timer(&mut gateway.stop().await, ALEX);
        gateway.start().await;
        gateway
    }

    pub async fn start(&mut self) {
        self.daemon = Some(self.computer.start_listening());
        self.computer.connects().await;
        let signal = &self.computer.signal;
        within(A_WHILE, || {
            !signal.held_keys(OurIdentity::Phone).one_time.is_empty()
        })
        .await;
    }

    /// Stops the daemon and opens its data.
    pub async fn stop(&mut self) -> Store {
        self.daemon.take().expect("running").stop().await;
        self.computer.base.store()
    }

    pub async fn restart(&mut self) {
        drop(self.stop().await);
        self.start().await;
    }

    /// Without waiting for a connection, which there is none to have.
    pub async fn restart_offline(&mut self) {
        drop(self.stop().await);
        self.daemon = Some(self.computer.start_listening());
    }

    pub fn signal(&self) -> &SimulatedSignal {
        &self.computer.signal
    }

    pub fn handle(&self, command: StateCommand) {
        self.daemon.as_ref().expect("running").state.handle(command);
    }

    pub fn warnings(&self) -> Vec<String> {
        self.daemon
            .as_ref()
            .expect("running")
            .state
            .report()
            .warnings
    }

    /// Delivers `envelope` and waits until the daemon is done with it.
    pub async fn delivers(&self, envelope: &[u8]) {
        let signal = &self.computer.signal;
        let before = signal.acknowledged();
        signal.send(envelope);
        within(A_WHILE, || signal.acknowledged() > before).await;
    }

    pub async fn alex_writes(&mut self, message: &Written) {
        let envelope = self.alex.writes(message);
        self.delivers(&envelope).await;
    }

    pub fn try_send(&self, chat: AccountId, text: &str) -> Result<SendId, SendRefusal> {
        let (reply, mut answer) = oneshot::channel();
        self.handle(StateCommand::Send(SendCommand::Queue {
            chat,
            text: text.to_owned(),
            reply,
        }));
        answer.try_recv().expect("answered")
    }

    /// Asks what the daemon would do next and takes no notice of the answer.
    pub fn drop_next_step(&self) {
        let (reply, step) = oneshot::channel();
        drop(step);
        let link = LinkNumber::saved(1);
        let accounts = self.checked_accounts(link);
        self.handle(StateCommand::Send(SendCommand::Next {
            link,
            accounts,
            reply,
        }));
    }

    /// Another contact, whom nothing goes wrong with.
    pub async fn with_blake(&mut self) -> SimulatedContact {
        let mut blake = self.computer.signal.contact(BLAKE);
        let mut store = self.stop().await;
        let contact = Contact {
            approval: ApprovalId::from_bytes([0x4d; 16]),
            account: BLAKE,
            name: Name::parse("blake").expect("a name"),
            identity: blake.identity(),
        };
        store.approve(link_of(&store), &contact).expect("approved");
        drop(store);
        self.computer
            .base
            .write_settings(&app_with_alex_and("blake"));
        self.start().await;
        blake.start_session(FIRST_ACCOUNT, OurIdentity::Account);
        blake
    }

    fn decided<Done>(
        &self,
        command: impl FnOnce(oneshot::Sender<Result<Done, TrustDenial>>) -> TrustCommand,
    ) -> Result<Done, TrustDenial> {
        let (reply, mut answer) = oneshot::channel();
        self.handle(StateCommand::Trust(command(reply)));
        answer.try_recv().expect("answered")
    }

    /// Approves as the control layer does once the administrator has confirmed what was shown.
    pub fn approve(
        &self,
        account: AccountId,
        identity: Identity,
        name: &str,
    ) -> Result<ContactEntry, TrustDenial> {
        let name = Name::parse(name).expect("a name");
        let proposed =
            self.decided(|reply| TrustCommand::ProposeApproval(account, name.clone(), reply))?;
        self.decided(|reply| TrustCommand::Approve(proposed, name, identity, reply))
    }

    /// Verifies as the control layer does once the administrator has compared the safety number.
    pub fn verify(&self, name: &str, identity: Identity) -> Result<(), TrustDenial> {
        let name = Name::parse(name).expect("a name");
        let proposed = self.decided(|reply| TrustCommand::ProposeVerification(name, reply))?;
        self.decided(|reply| TrustCommand::Verify(proposed, identity, reply))
    }

    pub fn send(&self, text: &str) -> SendId {
        self.try_send(ALEX, text).expect("accepted")
    }

    /// What the daemon would do next over its connection.
    pub fn step(&self) -> SendStep {
        let (reply, mut step) = oneshot::channel();
        let link = LinkNumber::saved(1);
        let accounts = self.checked_accounts(link);
        self.handle(StateCommand::Send(SendCommand::Next {
            link,
            accounts,
            reply,
        }));
        step.try_recv().expect("a step")
    }

    fn checked_accounts(
        &self,
        link: LinkNumber,
    ) -> Vec<(sig_comm_core::assignment::AppBinding, Option<bool>)> {
        let (reply, mut apps) = oneshot::channel();
        self.handle(StateCommand::Send(SendCommand::Accounts { link, reply }));
        check_send_accounts(&*self.computer.host, apps.try_recv().expect("accounts"))
    }

    /// Accepts the part that is due as Signal would, without a connection to copy it over.
    pub fn accept_without_a_connection(&self, send: SendId) {
        let SendStep::Submit { number, .. } = self.step() else {
            panic!("a part to submit");
        };
        self.handle(StateCommand::Send(SendCommand::Answered {
            link: LinkNumber::saved(1),
            send,
            number,
            answer: SubmissionAnswer::Accepted,
        }));
    }

    pub fn untrust(&self, name: &str) {
        let (reply, mut answer) = oneshot::channel();
        let name = Name::parse(name).expect("a name");
        self.handle(StateCommand::Trust(TrustCommand::Untrust(name, reply)));
        answer.try_recv().expect("answered").expect("removed");
    }

    /// The results of these sends, read once the daemon has stopped.
    pub async fn results<const COUNT: usize>(
        &mut self,
        sends: [SendId; COUNT],
    ) -> [Option<SendResult>; COUNT] {
        let store = self.stop().await;
        sends.map(|send| {
            let result = store.send_result(send).expect("read");
            result.map(|(_, result)| result)
        })
    }
}
