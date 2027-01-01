use super::*;

#[test]
fn unreadable_store_backs_off_and_a_press_restarts_it() {
    let (pause, pauses) = mpsc::channel();
    let (tick, ticks) = mpsc::channel();
    let mut driver = Driver::retrying_with_wait(
        || Ok(Box::new(crate::Unavailable)),
        Arc::new(|| {}),
        move |input, duration| {
            pause
                .send(duration)
                .map_err(|_| mpsc::RecvTimeoutError::Disconnected)?;
            ticks
                .recv()
                .map_err(|_| mpsc::RecvTimeoutError::Disconnected)?;
            match input.try_recv() {
                Ok(change) => Ok(change),
                Err(mpsc::TryRecvError::Empty) => Err(mpsc::RecvTimeoutError::Timeout),
                Err(mpsc::TryRecvError::Disconnected) => Err(mpsc::RecvTimeoutError::Disconnected),
            }
        },
    );
    for seconds in [1, 2, 4, 8, 16, 30, 30] {
        assert_eq!(
            pauses
                .recv_timeout(std::time::Duration::from_secs(5))
                .unwrap(),
            std::time::Duration::from_secs(seconds)
        );
        tick.send(()).unwrap();
    }
    pauses
        .recv_timeout(std::time::Duration::from_secs(5))
        .unwrap();
    driver.retry();
    tick.send(()).unwrap();
    assert_eq!(
        pauses
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap(),
        std::time::Duration::from_secs(1)
    );
    assert_eq!(driver.answers().len(), 9);
    driver.changes.take();
    tick.send(()).unwrap();
}
