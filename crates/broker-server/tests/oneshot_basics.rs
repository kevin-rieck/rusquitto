use tokio::sync::oneshot;

#[tokio::test]
async fn oneshot_channel_send_received() {
    let (sender, receiver) = oneshot::channel::<u32>();
    sender.send(42).unwrap();
    let result = receiver.await;
    assert_eq!(result, Ok(42));
}

#[tokio::test]
async fn awaiting_reply_after_sender_dropped_returns_error() {
    let (sender, receiver) = oneshot::channel::<u32>();
    drop(sender);
    let result = receiver.await;
    assert!(result.is_err());
}

#[tokio::test]
async fn spawned_task_sends_oneshot_reply() {
    let (sender, receiver) = oneshot::channel::<u32>();
    let handle = tokio::spawn(async move {
        sender.send(42).unwrap();
    });
    let result = receiver.await;
    handle.await.unwrap();
    assert_eq!(result, Ok(42));
}
