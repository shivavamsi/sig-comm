//! What a decrypted message amounts to, for each kind Signal's apps send.

use proptest::prelude::*;
use sig_comm_core::admission::{DiscardReason, Meaning};
use sig_comm_core::chat_timer::ChatTimer;
use sig_comm_core::group::GroupKey;
use sig_comm_core::link::AccountId;
use sig_comm_core::text_message::TextMessage;
use sig_comm_signal::content::{GroupContext, Reading, SentCopy, Writer, pad, read, unpad};
use sig_comm_signal::simulation::messages::{
    Carried, Flag, Odd, Other, Written, odd_copy_by_phone, other, sent_by_phone,
};

const SENT: u64 = 1_798_000_000_000;
const SAM: AccountId = AccountId::from_bytes([0x5a; 16]);

const FAMILY: GroupKey = GroupKey::from_bytes([7; 32]);

fn meaning(plaintext: &[u8]) -> Meaning {
    read(plaintext, Some(SENT), Writer::Contact).meaning
}

fn written(message: &Written) -> Meaning {
    meaning(&message.encoded(SENT))
}

const fn timer(seconds: u32, version: u32) -> ChatTimer {
    ChatTimer { seconds, version }
}

fn text(body: &str) -> Meaning {
    Meaning::Text {
        text: TextMessage::new(body.to_owned()).expect("a text"),
        timer: Some(timer(0, 1)),
    }
}

fn discarded(reason: DiscardReason) -> Meaning {
    Meaning::Discard {
        reason,
        timer: Some(timer(0, 1)),
    }
}

const UNREADABLE: Meaning = Meaning::Discard {
    reason: DiscardReason::Unreadable,
    timer: None,
};

const NOTHING: Meaning = Meaning::Control { timer: None };

#[test]
fn takes_a_standalone_text() {
    assert_eq!(
        written(&Written::text("Is the build done?")),
        text("Is the build done?")
    );
}

#[test]
fn takes_the_text_and_leaves_what_only_decorates_it() {
    for carried in [Carried::Quote, Carried::LinkPreview, Carried::Mention] {
        let message = Written::text("yes").with(carried);
        assert_eq!(written(&message), text("yes"), "{carried:?}");
    }
    let forwarded = Written::text("yes").flagged(Flag::Forwarded);
    assert_eq!(written(&forwarded), text("yes"));
    // Version 8 is the newest that Signal's apps define.
    assert_eq!(written(&Written::text("yes").requiring(8)), text("yes"));
}

#[test]
fn discards_everything_else_a_message_can_carry_with_or_without_a_text() {
    for carried in [
        Carried::File,
        Carried::Reaction,
        Carried::Deletion,
        Carried::AdminDeletion,
        Carried::Sticker,
        Carried::Payment,
        Carried::SharedContact,
        Carried::GroupCall,
        Carried::GiftBadge,
        Carried::NewPoll,
        Carried::PollVote,
        Carried::PollEnd,
        Carried::Pin,
        Carried::Unpin,
        Carried::StoryReply,
        Carried::ViewOnce,
    ] {
        for message in [Written::text("a caption"), Written::empty()] {
            assert_eq!(
                written(&message.with(carried)),
                discarded(DiscardReason::Unsupported),
                "{carried:?}"
            );
        }
    }
    assert_eq!(
        written(&Written::text("new").requiring(9)),
        discarded(DiscardReason::Unsupported)
    );
}

#[test]
fn discards_a_text_whose_rest_is_attached_as_a_file() {
    let message = Written::text("the first 2048 bytes").with(Carried::RestOfTheText);
    assert_eq!(written(&message), discarded(DiscardReason::LongText));
}

#[test]
fn takes_65536_bytes_of_text_and_no_more() {
    let longest = "a".repeat(65_536);
    assert_eq!(written(&Written::text(&longest)), text(&longest));
    assert_eq!(
        written(&Written::text(&"a".repeat(65_537))),
        discarded(DiscardReason::TextTooLarge)
    );
}

#[test]
fn discards_a_disappearing_message_and_notes_the_timer() {
    let message = Written::text("gone soon").timer(3_600, 2);
    assert_eq!(
        written(&message),
        Meaning::Discard {
            reason: DiscardReason::Disappearing,
            timer: Some(timer(3_600, 2)),
        }
    );
}

#[test]
fn takes_a_timer_change_for_control() {
    let change = Written::empty().flagged(Flag::TimerUpdate);
    assert_eq!(
        written(&change.clone().timer(60, 4)),
        Meaning::Control {
            timer: Some(timer(60, 4))
        }
    );
    assert_eq!(
        written(&change.timer(0, 5)),
        Meaning::Control {
            timer: Some(timer(0, 5))
        }
    );
}

#[test]
fn learns_no_timer_from_housekeeping_or_from_a_group() {
    for flag in [Flag::ProfileKeyUpdate, Flag::EndSession] {
        assert_eq!(
            written(&Written::empty().flagged(flag)),
            NOTHING,
            "{flag:?}"
        );
        assert_eq!(
            written(&Written::text("x").flagged(flag)),
            NOTHING,
            "{flag:?}"
        );
    }
    // A message with nothing in it says nothing about the chat.
    assert_eq!(written(&Written::empty()), NOTHING);
}

#[test]
fn says_which_group_a_message_was_written_in() {
    let written_in = Written::text("to the group").in_group(FAMILY, 4);
    let reading = read(&written_in.encoded(SENT), Some(SENT), Writer::Contact);
    let context = GroupContext {
        key: FAMILY,
        revision: 4,
    };

    assert_eq!(reading.group, Some(context));
    // A group's timer is Signal's to say, so its messages teach none.
    assert_eq!(
        reading.meaning,
        Meaning::Text {
            text: TextMessage::new("to the group".to_owned()).expect("a text"),
            timer: None,
        }
    );
    let disappearing = written_in.timer(60, 9);
    assert_eq!(
        meaning(&disappearing.encoded(SENT)),
        Meaning::Discard {
            reason: DiscardReason::Disappearing,
            timer: None,
        }
    );
    // Without a group key there is no telling which group, and it is no direct message either.
    let nameless = read(&other(Other::GroupWithoutKey), Some(0), Writer::Contact);
    assert_eq!((nameless.meaning, nameless.group), (UNREADABLE, None));
    // A direct message names no group.
    let direct = Written::text("hi").encoded(SENT);
    assert_eq!(read(&direct, Some(SENT), Writer::Contact).group, None);
}

#[test]
fn hands_over_the_key_a_device_writes_to_groups_with() {
    let reading = read(&other(Other::SenderKey), Some(SENT), Writer::Contact);

    assert_eq!(reading.sender_key, Some(vec![0; 4]));
    assert_eq!(reading.meaning, NOTHING);
    let text = Written::text("hi").encoded(SENT);
    assert_eq!(read(&text, Some(SENT), Writer::Contact).sender_key, None);
}

#[test]
fn counts_an_edit_a_call_or_a_story_as_unsupported() {
    for kind in [Other::Edit, Other::Call, Other::Story] {
        assert_eq!(
            meaning(&other(kind)),
            Meaning::Discard {
                reason: DiscardReason::Unsupported,
                timer: None,
            },
            "{kind:?}"
        );
    }
}

#[test]
fn takes_receipts_typing_and_protocol_housekeeping_for_control() {
    for kind in [
        Other::Receipt,
        Other::Typing,
        Other::Padding,
        Other::RetryRequest,
        Other::SenderKey,
        Other::PhoneNumberSignature,
        Other::Nothing,
    ] {
        assert_eq!(meaning(&other(kind)), NOTHING, "{kind:?}");
    }
}

fn from_own_device(plaintext: &[u8]) -> Reading {
    read(plaintext, Some(SENT), Writer::OurDevice)
}

const fn copy_to(to: Option<AccountId>) -> SentCopy {
    SentCopy {
        to,
        milliseconds: Some(SENT),
    }
}

#[test]
fn reads_what_the_accounts_phone_sent_as_it_reads_a_text() {
    let reading = from_own_device(&sent_by_phone(SAM, &Written::text("on my way"), SENT));

    assert_eq!(reading.meaning, text("on my way"));
    assert_eq!(reading.sent_copy, Some(copy_to(Some(SAM))));
    assert_eq!(reading.group, None);
    // Neither what was written nor to whom shows by accident.
    let shown = format!("{reading:?}");
    assert!(
        !shown.contains("on my way") && !shown.contains("90, 90"),
        "{shown}"
    );

    for (written, expected) in [
        (
            Written::text("a caption").with(Carried::File),
            discarded(DiscardReason::Unsupported),
        ),
        (
            Written::text("gone soon").timer(60, 2),
            Meaning::Discard {
                reason: DiscardReason::Disappearing,
                timer: Some(timer(60, 2)),
            },
        ),
        (
            Written::empty().flagged(Flag::TimerUpdate).timer(60, 4),
            Meaning::Control {
                timer: Some(timer(60, 4)),
            },
        ),
    ] {
        let reading = from_own_device(&sent_by_phone(SAM, &written, SENT));
        assert_eq!(reading.meaning, expected);
    }
}

#[test]
fn names_no_chat_partner_for_what_the_phone_wrote_in_a_group() {
    let written = Written::text("hi").in_group(FAMILY, 4);
    let copy = odd_copy_by_phone(Odd::Unaddressed, SAM, &written, SENT);

    let reading = from_own_device(&copy);

    assert!(matches!(reading.meaning, Meaning::Text { .. }));
    assert_eq!(reading.group.map(|group| group.key), Some(FAMILY));
    assert_eq!(reading.sent_copy, Some(copy_to(None)));
}

#[test]
fn takes_no_text_from_a_copy_that_is_not_of_a_message_to_a_chat() {
    let written = Written::text("on my way");
    for odd in [Odd::RecipientUpdate, Odd::ToPhoneNumber, Odd::Unaddressed] {
        let reading = from_own_device(&odd_copy_by_phone(odd, SAM, &written, SENT));
        assert_eq!(reading.meaning, NOTHING, "{odd:?}");
        assert_eq!(reading.sent_copy, None, "{odd:?}");
    }
    // Two times that disagree give no text, and the chat's timer is still learned.
    let reading = from_own_device(&odd_copy_by_phone(Odd::AnotherTime, SAM, &written, SENT));
    assert_eq!(
        reading.meaning,
        Meaning::Control {
            timer: Some(timer(0, 1))
        }
    );
    assert_eq!(
        reading.sent_copy,
        Some(SentCopy {
            to: Some(SAM),
            milliseconds: None
        })
    );
    // A text sent as if to us by our own device is housekeeping, and so is what else it syncs.
    for plaintext in [written.encoded(SENT), other(Other::SyncedContacts)] {
        let reading = from_own_device(&plaintext);
        assert_eq!(reading.meaning, NOTHING);
        assert_eq!(reading.sent_copy, None);
    }
    // Only our own devices may tell us what we sent.
    assert_eq!(
        meaning(&sent_by_phone(SAM, &written, SENT)),
        Meaning::Discard {
            reason: DiscardReason::Unsupported,
            timer: None,
        }
    );
}

#[test]
fn refuses_a_message_whose_time_differs_from_its_envelopes() {
    let message = Written::text("replayed").encoded(SENT);

    assert_eq!(
        read(&message, Some(SENT + 1), Writer::Contact).meaning,
        UNREADABLE
    );
    assert_eq!(read(&message, None, Writer::Contact).meaning, UNREADABLE);
}

#[test]
fn pads_as_signals_apps_do_and_takes_the_padding_off_again() {
    for (length, padded) in [(0, 79), (78, 79), (79, 159), (158, 159), (159, 239)] {
        let content = vec![3; length];
        assert_eq!(pad(&content).len(), padded, "{length}");
        assert_eq!(unpad(&pad(&content)), Some(content.as_slice()));
    }
    // Content may end like padding does.
    let content = [1, 0x80, 0, 0];
    assert_eq!(unpad(&pad(&content)), Some(content.as_slice()));
}

#[test]
fn refuses_bytes_without_valid_padding() {
    for bytes in [&[][..], &[0, 0, 0], &[1, 2, 3], &[0x80, 1]] {
        assert_eq!(unpad(bytes), None, "{bytes:?}");
        assert_eq!(meaning(bytes), UNREADABLE, "{bytes:?}");
    }
    // Padded, and not a message.
    assert_eq!(meaning(&pad(&[0xff; 40])), UNREADABLE);
}

proptest! {
    #[test]
    fn reads_any_bytes_without_failing(bytes in proptest::collection::vec(any::<u8>(), 0..4_096)) {
        let _meaning = meaning(&bytes);
        let _meaning = read(&pad(&bytes), Some(SENT), Writer::OurDevice);
    }
}
