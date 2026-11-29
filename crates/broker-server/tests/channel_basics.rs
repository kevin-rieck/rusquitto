use tokio::sync::mpsc::{self, error::TrySendError};

#[test]
fn producer_consumer_test() {
    let (sender, _receiver) = mpsc::channel::<u32>(1);
    sender.try_send(10).unwrap();
    assert!(matches!(sender.try_send(20), Err(TrySendError::Full(20))));
}
