use tokio::sync::mpsc;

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
