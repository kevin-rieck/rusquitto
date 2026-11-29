use tokio::sync::mpsc::{self, error::TrySendError};

#[test]
fn producer_consumer_test() {
    let (sender, _receiver) = mpsc::channel::<u32>(1);
    sender.try_send(10).unwrap();
    assert!(matches!(sender.try_send(20), Err(TrySendError::Full(20))));
}

#[test]
fn sending_to_dropped_receiver_will_error_with_closed() {
    let (sender, receiver) = mpsc::channel::<u32>(1);
    drop(receiver);
    assert!(matches!(sender.try_send(10), Err(TrySendError::Closed(10))));
}

#[test]
fn reserved_slot_remains_available_to_permit() {
    let (sender, mut receiver) = mpsc::channel::<u32>(1);
    let permit = sender.clone().try_reserve_owned().unwrap();
    assert_eq!(sender.try_send(20), Err(TrySendError::Full(20)));
    permit.send(10);
    let result = receiver.try_recv();
    assert_eq!(result, Ok(10));
}
