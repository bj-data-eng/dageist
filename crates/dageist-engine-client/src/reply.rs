//! The channels on which the actor answers a thread that waits for it.
//!
//! A caller thread does not poll for an answer: it parks until its deadline. What it waits for
//! wakes it: an answer or the end of the channel, through this module, and the cancellation of
//! its request, through a hook of the request. A park token is sticky, so a wake that comes before
//! the park is not lost, and a wake that finds nothing new only sends the caller around its loop
//! once more.

use std::sync::mpsc::{self, Receiver, SendError, SyncSender, TrySendError};
use std::thread::{self, Thread};

/// The sending end of a channel that wakes the thread that made it.
pub(crate) struct Reply<T> {
    sender: Option<SyncSender<T>>,
    waiter: Thread,
}

/// Makes a channel of capacity one whose receiver is the current thread.
pub(crate) fn reply_channel<T>() -> (Reply<T>, Receiver<T>) {
    let (sender, receiver) = mpsc::sync_channel(1);
    (
        Reply {
            sender: Some(sender),
            waiter: thread::current(),
        },
        receiver,
    )
}

impl<T> Reply<T> {
    /// Sends a value and wakes the waiter.
    pub(crate) fn send(&self, value: T) -> Result<(), SendError<T>> {
        let sent = self
            .sender
            .as_ref()
            .expect("a reply keeps its sender until it is dropped")
            .send(value);
        self.waiter.unpark();
        sent
    }

    /// Sends a value without waiting for room, and wakes the waiter.
    pub(crate) fn try_send(&self, value: T) -> Result<(), TrySendError<T>> {
        let sent = self
            .sender
            .as_ref()
            .expect("a reply keeps its sender until it is dropped")
            .try_send(value);
        self.waiter.unpark();
        sent
    }
}

impl<T> Drop for Reply<T> {
    fn drop(&mut self) {
        // The end of the channel is an answer too, so it is visible before the waiter wakes.
        self.sender.take();
        self.waiter.unpark();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::TryRecvError;
    use std::time::{Duration, Instant};

    use super::*;

    /// The deadlines of these tests are far beyond it, so a waiter that is not woken fails them.
    const WAKE_BOUND: Duration = Duration::from_secs(20);

    #[test]
    fn an_answer_wakes_a_waiter_that_parks_for_a_long_time() {
        let (reply, receiver) = reply_channel::<u8>();
        let started = Instant::now();
        let observed = thread::scope(|scope| {
            scope.spawn(move || {
                thread::sleep(Duration::from_millis(30));
                reply.send(7).expect("the receiver is held");
            });
            loop {
                match receiver.try_recv() {
                    Ok(value) => break value,
                    Err(TryRecvError::Empty) => {
                        assert!(
                            started.elapsed() < WAKE_BOUND,
                            "no wake came with the answer"
                        );
                        thread::park_timeout(Duration::from_secs(600));
                    }
                    Err(TryRecvError::Disconnected) => panic!("the answer was lost"),
                }
            }
        });
        assert_eq!(observed, 7);
    }

    #[test]
    fn the_end_of_a_channel_wakes_a_waiter_and_is_seen_when_it_wakes() {
        let (reply, receiver) = reply_channel::<u8>();
        let started = Instant::now();
        thread::scope(|scope| {
            scope.spawn(move || {
                thread::sleep(Duration::from_millis(30));
                drop(reply);
            });
            loop {
                match receiver.try_recv() {
                    Err(TryRecvError::Disconnected) => break,
                    Err(TryRecvError::Empty) => {
                        assert!(
                            started.elapsed() < WAKE_BOUND,
                            "no wake came with the end of the channel"
                        );
                        thread::park_timeout(Duration::from_secs(600));
                    }
                    Ok(_) => panic!("nothing was sent"),
                }
            }
        });
    }
}
