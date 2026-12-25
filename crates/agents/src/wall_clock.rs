/// Returns at the wall-clock time `at_ms`. A tokio timer stands still while a Mac sleeps, so on
/// Apple systems the kernel holds an absolute one.
#[cfg(target_vendor = "apple")]
pub(crate) async fn until(at_ms: i64, now_ms: i64) {
    if let Err(error) = kernel_timer(at_ms).await {
        log::warn!("agents: could not set a wall-clock timer: {error}");
        sleep(at_ms, now_ms).await;
    }
}

#[cfg(target_vendor = "apple")]
async fn kernel_timer(at_ms: i64) -> std::io::Result<()> {
    use nix::sys::event::{EventFilter, EventFlag, FilterFlag, KEvent, Kqueue};

    let queue = Kqueue::new()?;
    let timer = KEvent::new(
        1,
        EventFilter::EVFILT_TIMER,
        EventFlag::EV_ADD | EventFlag::EV_ONESHOT,
        FilterFlag::NOTE_ABSOLUTE | FilterFlag::NOTE_USECONDS,
        isize::try_from(at_ms.saturating_mul(1000)).unwrap_or(isize::MAX),
        0,
    );
    queue.kevent(&[timer], &mut [], None)?;
    tokio::io::unix::AsyncFd::with_interest(
        std::os::fd::OwnedFd::from(queue),
        tokio::io::Interest::READABLE,
    )?
    .readable()
    .await?
    .retain_ready();
    Ok(())
}

#[cfg(not(target_vendor = "apple"))]
pub(crate) async fn until(at_ms: i64, now_ms: i64) {
    sleep(at_ms, now_ms).await;
}

async fn sleep(at_ms: i64, now_ms: i64) {
    let wait = at_ms.saturating_sub(now_ms).max(0).unsigned_abs();
    tokio::time::sleep(std::time::Duration::from_millis(wait)).await;
}
