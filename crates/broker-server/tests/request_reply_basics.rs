use tokio::sync::mpsc;
use tokio::sync::oneshot;

#[tokio::test]
async fn queued_request_receives_oneshot_reply() {
    let (r_sender, mut r_receiver) = mpsc::channel::<(u32, oneshot::Sender<u32>)>(1);
    let (o_sender, o_receiver) = oneshot::channel::<u32>();
    let handle = tokio::spawn(async move {
        let (result, reply_sender) = r_receiver.recv().await.unwrap();
        reply_sender.send(result * 2).unwrap();
    });
    r_sender.try_send((21, o_sender)).unwrap();
    let reply = o_receiver.await.unwrap();
    handle.await.unwrap();
    assert_eq!(reply, 42);
}

#[tokio::test]
async fn worker_handles_multiple_requests_then_stops() {
    let (r_sender, mut r_receiver) = mpsc::channel::<(u32, oneshot::Sender<u32>)>(1);
    let handle = tokio::spawn(async move {
        while let Some(request) = r_receiver.recv().await {
            let (received, reply_sender) = request;
            reply_sender.send(received * 2).unwrap();
        }
    });
    let (o_sender, o_receiver) = oneshot::channel::<u32>();
    r_sender.try_send((21, o_sender)).unwrap();
    assert_eq!(o_receiver.await.unwrap(), 42);
    let (o_sender, o_receiver) = oneshot::channel::<u32>();
    r_sender.try_send((10, o_sender)).unwrap();
    assert_eq!(o_receiver.await.unwrap(), 20);
    drop(r_sender);
    handle.await.unwrap();
}
