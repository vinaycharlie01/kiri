//! Blocking work off the UI thread, answered on it.
//!
//! The application services are synchronous (they talk to a socket), so a
//! job runs on Rune's shared task pool and returns a closure that applies its
//! result to the state. That closure travels back through a channel; the
//! window's `Waker` makes the next frame run `poll`, which drains it. Tests
//! run jobs inline instead, so a frame later the answer is there, every time.

use std::sync::mpsc::{Receiver, Sender, channel};

use rune::{Tx, Waker};

use crate::app::Kai;

/// A job's answer: how it changes the state.
pub type Apply = Box<dyn FnOnce(&mut Kai, &mut Tx) + Send>;

pub struct Jobs {
    tx: Sender<Apply>,
    rx: Receiver<Apply>,
    waker: Option<Waker>,
    inline: bool,
}

impl std::fmt::Debug for Jobs {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Jobs")
            .field("inline", &self.inline)
            .finish_non_exhaustive()
    }
}

impl Jobs {
    pub fn new(inline: bool) -> Self {
        let (tx, rx) = channel();
        Self {
            tx,
            rx,
            waker: None,
            inline,
        }
    }

    pub fn set_waker(&mut self, waker: Waker) {
        self.waker = Some(waker);
    }

    /// Runs `work` off the UI thread (inline in tests); its answer is applied
    /// at the next `poll`.
    pub fn run(&self, name: &str, work: impl FnOnce() -> Apply + Send + 'static) {
        if self.inline {
            let _ = self.tx.send(work());
            return;
        }
        let (tx, waker) = self.handle();
        let spawned = rune::task::spawn(name, move || {
            let _ = tx.send(work());
            if let Some(wake) = waker {
                wake();
            }
        });
        if let Err(e) = spawned {
            let reason = e.to_string();
            let _ = self.tx.send(Box::new(move |s: &mut Kai, _: &mut Tx| {
                s.fail(format!("Kai could not start background work: {reason}"));
            }));
        }
    }

    /// A sender and waker for long-lived services (the engine event watcher).
    pub fn handle(&self) -> (Sender<Apply>, Option<Waker>) {
        (self.tx.clone(), self.waker.clone())
    }

    /// The answers that arrived since the last frame.
    pub fn drain(&self) -> Vec<Apply> {
        self.rx.try_iter().collect()
    }
}
