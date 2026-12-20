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
