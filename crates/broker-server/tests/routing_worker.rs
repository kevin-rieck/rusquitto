use broker_server::{BrokerCommand, run_routing_worker};
use tokio::sync::{mpsc, oneshot};

#[tokio::test]
async fn opening_session_returns_session_id() {
    let (sender, receiver) = mpsc::channel(1);
    let worker = tokio::spawn(run_routing_worker(receiver));
    let (id_sender, id_receiver) = oneshot::channel();
    let command = BrokerCommand::OpenSession { reply: id_sender };
    sender.try_send(command).unwrap();
    id_receiver.await.unwrap();
    drop(sender);
    worker.await.unwrap();
}

#[tokio::test]
async fn abandoned_session_reply_removes_session() {
    let (sender, receiver) = mpsc::channel(1);
    let worker = tokio::spawn(run_routing_worker(receiver));
    let (id_sender, id_receiver) = oneshot::channel();
    drop(id_receiver);
    sender
        .send(BrokerCommand::OpenSession { reply: id_sender })
        .await
        .unwrap();
    let (count_sender, count_receiver) = oneshot::channel();
    sender
        .send(BrokerCommand::SessionCount {
            reply: count_sender,
        })
        .await
        .unwrap();
    let count = count_receiver.await.unwrap();
    assert_eq!(count, 0);
    drop(sender);
    worker.await.unwrap();
}

#[tokio::test]
async fn close_session_removes_session() {
    // Setup
    let (command_tx, command_rx) = mpsc::channel(1);
    let (open_tx, open_rx) = oneshot::channel();
    let (count_tx, count_rx) = oneshot::channel();
    let worker = tokio::spawn(run_routing_worker(command_rx));

    // Open session
    command_tx
        .send(BrokerCommand::OpenSession { reply: open_tx })
        .await
        .unwrap();
    let session_id = open_rx.await.unwrap();

    // Verify session count
    command_tx
        .send(BrokerCommand::SessionCount { reply: count_tx })
        .await
        .unwrap();
    let count = count_rx.await.unwrap();
    assert_eq!(count, 1);

    // Close session
    command_tx
        .send(BrokerCommand::CloseSession { session_id })
        .await
        .unwrap();

    // Verify count again
    let (count_tx, count_rx) = oneshot::channel();
    command_tx
        .send(BrokerCommand::SessionCount { reply: count_tx })
        .await
        .unwrap();
    let count = count_rx.await.unwrap();
    assert_eq!(count, 0);

    // Shutdown
    drop(command_tx);
    worker.await.unwrap();
}
