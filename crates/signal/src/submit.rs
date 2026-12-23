//! Hands one message, encrypted for each device of its destination, to Signal over the daemon's
//! own connection, and says what the answer means.

use std::time::Duration;

use libsignal_net::chat::ChatConnection;
use libsignal_net::infra::errors::RetryLater;
use libsignal_net_chat::api::messages::{
    AuthenticatedChatApi as _, SingleOutboundMessage, UnsealedMessageContents, UnsealedSendFailure,
};
use libsignal_net_chat::api::{Auth, RequestError};
use libsignal_protocol::{Aci, CiphertextMessageType, DeviceId as SignalDeviceId, Timestamp};
use sig_comm_core::account::DeviceId;
use sig_comm_core::limits::SUBMISSION_TIME_LIMIT;
use sig_comm_core::submission::{DeviceMessage, MessageKind, Submission};
use sig_comm_core::submission_answer::SubmissionAnswer;
use tokio::time::timeout;

struct Content<'message>(&'message DeviceMessage);

impl UnsealedMessageContents for Content<'_> {
    fn message_type(&self) -> CiphertextMessageType {
        match self.0.kind {
            MessageKind::FirstInSession => CiphertextMessageType::PreKey,
            MessageKind::InSession => CiphertextMessageType::Whisper,
            MessageKind::Unencrypted => CiphertextMessageType::Plaintext,
        }
    }

    fn serialize(&self) -> &[u8] {
        &self.0.content
    }
}

/// Said when there is nothing to submit, which Signal's library does not accept: nothing was taken,
/// and the devices have to be looked up.
const NOTHING_TO_SUBMIT: SubmissionAnswer = SubmissionAnswer::DevicesChanged {
    missing: Vec::new(),
    extra: Vec::new(),
    stale: Vec::new(),
};

pub(crate) async fn submit(chat: &ChatConnection, submission: &Submission) -> SubmissionAnswer {
    let contents: Option<Vec<_>> = submission
        .messages
        .iter()
        .map(|message| {
            Some(SingleOutboundMessage {
                device_id: SignalDeviceId::new(message.device.number()).ok()?,
                registration_id: message.registration_id,
                contents: Content(message),
            })
        })
        .collect();
    let Some(contents) = contents.filter(|contents| !contents.is_empty()) else {
        return NOTHING_TO_SUBMIT;
    };
    let destination = Aci::from_uuid_bytes(*submission.destination.bytes());
    let sent = Timestamp::from_epoch_millis(submission.sent_milliseconds);
    let (online_only, urgent) = (false, true);
    let authenticated = Auth(chat);
    let answer =
        authenticated.send_message(destination.into(), sent, &contents, online_only, urgent);
    // The library waits without a limit of its own.
    match timeout(SUBMISSION_TIME_LIMIT, answer).await {
        Ok(outcome) => meaning_of(outcome),
        Err(_too_late) => SubmissionAnswer::InDoubt,
    }
}

fn waited(later: RetryLater) -> Duration {
    Duration::from_secs(later.retry_after_seconds.into())
}

fn meaning_of(outcome: Result<(), RequestError<UnsealedSendFailure>>) -> SubmissionAnswer {
    let numbers = |devices: Vec<SignalDeviceId>| {
        devices
            .into_iter()
            .filter_map(|device| DeviceId::new(u8::from(device)))
            .collect()
    };
    match outcome {
        Ok(()) => SubmissionAnswer::Accepted,
        Err(RequestError::Other(UnsealedSendFailure::ServiceIdNotFound)) => {
            SubmissionAnswer::NoSuchAccount
        }
        Err(RequestError::Other(UnsealedSendFailure::MismatchedDevices(mismatch))) => {
            SubmissionAnswer::DevicesChanged {
                missing: numbers(mismatch.missing_devices),
                extra: numbers(mismatch.extra_devices),
                stale: numbers(mismatch.stale_devices),
            }
        }
        Err(RequestError::RetryLater(later)) => SubmissionAnswer::WaitRequested(waited(later)),
        Err(RequestError::Challenge(challenge)) => {
            SubmissionAnswer::Challenged(challenge.retry_later.map(waited))
        }
        // None of these excludes that Signal took the message.
        Err(
            RequestError::Timeout
            | RequestError::Disconnected(_)
            | RequestError::ServerSideError
            | RequestError::Unexpected { .. },
        ) => SubmissionAnswer::InDoubt,
    }
}
