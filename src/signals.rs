//! The signals that ask a program to stop (`kill`, Control-C, a closed
//! terminal), so that none of them ends FleetStrip in the middle of a picture
//! sent to the panel: cut off there, the panel can stop answering until it is
//! unplugged.

/// Holds the signals back from this thread and every thread made after it.
/// Called before any thread is made; `wait` then hears them.
pub fn hold() -> libc::sigset_t {
    // SAFETY: a set on the stack, filled and applied to this thread only.
    unsafe {
        let mut set: libc::sigset_t = std::mem::zeroed();
        libc::sigemptyset(&mut set);
        for signal in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP] {
            libc::sigaddset(&mut set, signal);
        }
        libc::pthread_sigmask(libc::SIG_BLOCK, &set, std::ptr::null_mut());
        set
    }
}

/// Waits for one of the `held` signals. False if there is no waiting for them.
pub fn wait(held: &libc::sigset_t) -> bool {
    let mut signal = 0;
    // SAFETY: `held` is a valid set, held back in this thread as in the others.
    unsafe { libc::sigwait(held, &mut signal) == 0 }
}
