//! The order an app's requests may come in: one introduction, then anything else. A chat named
//! in the introduction is the only one the connection may use.

use sig_comm_core::link::AccountId;

use crate::rejection::Rejection;
use crate::request::{Incoming, Refusal, Request, read_request};

/// The only version there is.
pub const VERSION: u64 = 1;

#[derive(Debug, Default)]
enum State {
    #[default]
    Waiting,
    Open {
        chat: Option<AccountId>,
    },
    Closed,
}

#[derive(Debug, Default)]
pub struct Session {
    state: State,
}

impl Session {
    /// What the line asks, if it may be asked now. An introduction opens nothing until the caller
    /// has been checked, which `opened` records.
    ///
    /// # Errors
    /// Refuses a line that is not a request, and one out of turn. The session is then closed if the
    /// refusal closes it.
    pub fn accept(&mut self, line: &[u8]) -> Result<Incoming, Refusal> {
        let refusal = match read_request(line) {
            Ok(incoming) => match self.turn(&incoming.request) {
                Ok(()) => return Ok(incoming),
                Err(rejection) => Refusal {
                    id: Some(incoming.id),
                    rejection,
                },
            },
            Err(refusal) => refusal,
        };
        self.refused(refusal.rejection);
        Err(refusal)
    }

    fn turn(&self, request: &Request) -> Result<(), Rejection> {
        match (&self.state, request) {
            (State::Waiting, Request::Hello(hello)) if hello.version != VERSION => {
                Err(Rejection::UnsupportedVersion)
            }
            (State::Waiting, Request::Hello(_)) => Ok(()),
            (State::Open { .. }, Request::Hello(_)) | (State::Waiting | State::Closed, _) => {
                Err(Rejection::InvalidRequest)
            }
            (State::Open { .. }, _) => Ok(()),
        }
    }

    /// The introduction was allowed. `chat` is the permanent ID of the chat it named, if it did.
    pub fn opened(&mut self, chat: Option<AccountId>) {
        if matches!(self.state, State::Waiting) {
            self.state = State::Open { chat };
        }
    }

    /// Records a refusal of the last request, and says whether the connection must close.
    pub fn refused(&mut self, rejection: Rejection) -> bool {
        if rejection.closes() || !matches!(self.state, State::Open { .. }) {
            self.state = State::Closed;
        }
        self.is_closed()
    }

    #[must_use]
    pub const fn is_open(&self) -> bool {
        matches!(self.state, State::Open { .. })
    }

    #[must_use]
    pub const fn is_closed(&self) -> bool {
        matches!(self.state, State::Closed)
    }

    #[must_use]
    pub fn may_use(&self, chat: AccountId) -> bool {
        match self.state {
            State::Open { chat: only } => only.is_none_or(|only| only == chat),
            State::Waiting | State::Closed => false,
        }
    }
}
