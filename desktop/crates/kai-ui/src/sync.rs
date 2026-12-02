//! Keeping the screens in step with the engine, as a `rune::machine`.
//!
//! One load runs at a time. A refresh asked for while one runs is remembered
//! and runs once it lands, so a burst of engine events costs two loads, not
//! one per event. Between loads the machine waits for its next periodic
//! refresh (a status line such as "Up 5 minutes" ages, and an engine that
//! comes back is noticed); that wait is a timer event, fed back by `poll`.

use rune::machine::{Attempt, Effects, Seq};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Sync {
    /// Nothing loading; the next periodic load is due at `due`, if any.
    Idle { due: Option<f64> },
    /// A load is out; `again` when another was asked for meanwhile.
    Loading { attempt: Attempt, again: bool },
}

impl Default for Sync {
    fn default() -> Self {
        Self::Idle { due: None }
    }
}

impl Sync {
    pub fn is_loading(&self) -> bool {
        matches!(self, Self::Loading { .. })
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SyncEvent {
    /// Someone wants fresh data: a click, an engine event, an action done.
    Request,
    /// The clock, from `poll`.
    Tick { now: f64 },
    /// A load answered.
    Loaded { attempt: Attempt, now: f64 },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SyncEffect {
    Load(Attempt),
    WakeAt(f64),
}

/// The transition. `every` is the periodic refresh interval in seconds.
pub fn step(
    seq: &mut Seq,
    sync: &mut Sync,
    event: SyncEvent,
    every: Option<f64>,
) -> Effects<SyncEffect> {
    match (*sync, event) {
        (Sync::Idle { .. }, SyncEvent::Request) => start(seq, sync),
        (Sync::Idle { due: Some(due) }, SyncEvent::Tick { now }) if now >= due => start(seq, sync),
        (Sync::Loading { attempt, .. }, SyncEvent::Request) => {
            *sync = Sync::Loading {
                attempt,
                again: true,
            };
            Effects::none()
        }
        (Sync::Loading { attempt, again }, SyncEvent::Loaded { attempt: a, now })
            if a == attempt =>
        {
            if again {
                start(seq, sync)
            } else {
                let due = every.map(|e| now + e);
                *sync = Sync::Idle { due };
                match due {
                    Some(due) => Effects::one(SyncEffect::WakeAt(due)),
                    None => Effects::none(),
                }
            }
        }
        // A stale answer, or a tick before its time: nothing changes.
        _ => Effects::none(),
    }
}

fn start(seq: &mut Seq, sync: &mut Sync) -> Effects<SyncEffect> {
    let attempt = seq.next();
    *sync = Sync::Loading {
        attempt,
        again: false,
    };
    Effects::one(SyncEffect::Load(attempt))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn effects(e: Effects<SyncEffect>) -> Vec<SyncEffect> {
        e.into_iter().collect()
    }

    #[test]
    fn a_request_loads_once_and_a_second_waits_for_the_first() {
        let (mut seq, mut sync) = (Seq::default(), Sync::default());
        let first = effects(step(&mut seq, &mut sync, SyncEvent::Request, Some(5.0)));
        let SyncEffect::Load(a) = first[0] else {
            panic!("{first:?}")
        };
        assert!(effects(step(&mut seq, &mut sync, SyncEvent::Request, Some(5.0))).is_empty());
        let next = effects(step(
            &mut seq,
            &mut sync,
            SyncEvent::Loaded {
                attempt: a,
                now: 1.0,
            },
            Some(5.0),
        ));
        assert!(
            matches!(next[..], [SyncEffect::Load(b)] if b != a),
            "{next:?}"
        );
    }

    #[test]
    fn after_a_load_the_next_one_is_due_on_the_interval() {
        let (mut seq, mut sync) = (Seq::default(), Sync::default());
        let SyncEffect::Load(a) =
            effects(step(&mut seq, &mut sync, SyncEvent::Request, Some(5.0)))[0]
        else {
            panic!()
        };
        assert_eq!(
            effects(step(
                &mut seq,
                &mut sync,
                SyncEvent::Loaded {
                    attempt: a,
                    now: 2.0
                },
                Some(5.0)
            )),
            [SyncEffect::WakeAt(7.0)]
        );
        assert!(
            effects(step(
                &mut seq,
                &mut sync,
                SyncEvent::Tick { now: 6.9 },
                Some(5.0)
            ))
            .is_empty()
        );
        assert!(matches!(
            effects(step(
                &mut seq,
                &mut sync,
                SyncEvent::Tick { now: 7.0 },
                Some(5.0)
            ))[..],
            [SyncEffect::Load(_)]
        ));
    }

    #[test]
    fn a_stale_answer_changes_nothing() {
        let (mut seq, mut sync) = (Seq::default(), Sync::default());
        let SyncEffect::Load(a) = effects(step(&mut seq, &mut sync, SyncEvent::Request, None))[0]
        else {
            panic!()
        };
        let before = sync;
        let stale = Attempt(a.0.wrapping_add(7));
        assert!(
            effects(step(
                &mut seq,
                &mut sync,
                SyncEvent::Loaded {
                    attempt: stale,
                    now: 1.0
                },
                None
            ))
            .is_empty()
        );
        assert_eq!(sync, before);
    }

    #[test]
    fn without_an_interval_nothing_is_scheduled() {
        let (mut seq, mut sync) = (Seq::default(), Sync::default());
        let SyncEffect::Load(a) = effects(step(&mut seq, &mut sync, SyncEvent::Request, None))[0]
        else {
            panic!()
        };
        assert!(
            effects(step(
                &mut seq,
                &mut sync,
                SyncEvent::Loaded {
                    attempt: a,
                    now: 1.0
                },
                None
            ))
            .is_empty()
        );
        assert_eq!(sync, Sync::Idle { due: None });
    }
}
