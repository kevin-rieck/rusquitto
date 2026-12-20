use tokio::sync::mpsc;
use tokio::sync::mpsc::error::TryRecvError;
use tokio::sync::oneshot;

struct CleanupGuard {
    value: u32,
    permit: Option<mpsc::OwnedPermit<u32>>,
}

impl Drop for CleanupGuard {
    fn drop(&mut self) {
        if let Some(permit) = self.permit.take() {
            permit.send(self.value);
        }
    }
}

impl CleanupGuard {
    fn disarm(&mut self) {
        self.permit.take();
    }
}

#[test]
fn dropping_guard_sends_reserved_value() {
    let (sender, mut receiver) = mpsc::channel::<u32>(1);
    let permit = sender.clone().try_reserve_owned().unwrap();
    let guard = CleanupGuard {
        value: 10,
        permit: Some(permit),
    };
    assert!(receiver.is_empty());
    drop(guard);
    assert_eq!(receiver.try_recv(), Ok(10));
}

#[test]
fn disarmed_guard_does_not_send() {
    let (sender, mut receiver) = mpsc::channel::<u32>(1);
    let permit = sender.clone().try_reserve_owned().unwrap();
    let mut guard = CleanupGuard {
        value: 10,
        permit: Some(permit),
    };
    assert_eq!(sender.capacity(), 0);
    guard.disarm();
    assert_eq!(sender.capacity(), 1);
    drop(guard);
    assert_eq!(receiver.try_recv(), Err(TryRecvError::Empty));
}

#[tokio::test]
async fn aborting_task_drops_cleanup_guard() {
    let (sender, mut receiver) = mpsc::channel::<u32>(1);
    let (ready_tx, ready_rx) = oneshot::channel::<()>();
    let handle = tokio::spawn(async move {
        let permit = sender.try_reserve_owned().unwrap();
        let _guard = CleanupGuard {
            value: 10,
            permit: Some(permit),
        };
        ready_tx.send(()).unwrap();
        std::future::pending::<()>().await;
    });
    ready_rx.await.unwrap();
    assert_eq!(receiver.try_recv(), Err(TryRecvError::Empty));
    handle.abort();
    let join_error = handle.await.unwrap_err();
    assert!(join_error.is_cancelled());
    assert_eq!(receiver.try_recv(), Ok(10));
}

#[tokio::test]
async fn aborting_task_with_disarmed_guard_does_not_send() {
    let (sender, mut receiver) = mpsc::channel::<u32>(1);
    let (ready_tx, ready_rx) = oneshot::channel::<()>();
    let handle = tokio::spawn(async move {
        let permit = sender.try_reserve_owned().unwrap();
        let mut guard = CleanupGuard {
            value: 10,
            permit: Some(permit),
        };
        guard.disarm();
        ready_tx.send(()).unwrap();
        std::future::pending::<()>().await;
    });
    ready_rx.await.unwrap();
    handle.abort();
    let join_error = handle.await.unwrap_err();
    assert!(join_error.is_cancelled());
    assert_eq!(receiver.try_recv(), Err(TryRecvError::Disconnected));
}
