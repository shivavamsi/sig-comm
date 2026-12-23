use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::SystemTime;

use sig_comm_core::signal_service::{ConnectionLost, Envelope};

fn envelope(acknowledged: &Arc<AtomicUsize>, room: Arc<()>) -> Envelope {
    let acknowledged = Arc::clone(acknowledged);
    Envelope::new(
        b"private words".to_vec(),
        SystemTime::UNIX_EPOCH,
        move || {
            acknowledged.fetch_add(1, Ordering::SeqCst);
            Ok::<_, ConnectionLost>(())
        },
        room,
    )
}

#[test]
fn acknowledges_only_when_asked_to() {
    let acknowledged = Arc::default();
    drop(envelope(&acknowledged, Arc::default()));
    assert_eq!(acknowledged.load(Ordering::SeqCst), 0);

    let kept = envelope(&acknowledged, Arc::default());
    assert_eq!(kept.content(), b"private words");
    assert_eq!(kept.delivered_at(), SystemTime::UNIX_EPOCH);
    assert_eq!(acknowledged.load(Ordering::SeqCst), 0);
    assert_eq!(kept.acknowledge(), Ok(()));
    assert_eq!(acknowledged.load(Ordering::SeqCst), 1);
}

#[test]
fn holds_its_room_until_it_is_gone() {
    let room = Arc::new(());
    let kept = envelope(&Arc::default(), Arc::clone(&room));
    assert_eq!(Arc::strong_count(&room), 2);
    drop(kept);
    assert_eq!(Arc::strong_count(&room), 1);
}

#[test]
fn shows_its_size_but_nothing_of_its_content() {
    let text = format!("{:?}", envelope(&Arc::default(), Arc::default()));
    assert!(text.contains("13"), "{text}");
    for secret in ["private", "112, 114"] {
        assert!(!text.contains(secret), "{text}");
    }
}
