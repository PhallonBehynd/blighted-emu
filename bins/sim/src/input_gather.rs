// SPDX-License-Identifier: AGPL-3.0-or-later
//! When the waiting input messages of the clients run. The players of one batch run side by side
//! ([`crate::world::SimWorld::client_inputs`]), but each client sends about one message a tick at a
//! time of its own, and a message that runs as it comes is a batch of one: live 2026-12-30, of
//! 4,891 ticks with two players only 298 ran them side by side, and the inputs took 8 ms with one
//! player and 16 ms with two. So with more than one player the messages wait for each other: until
//! every player has one, and at most until shortly before the next tick, which reads them.

/// The least and the most time kept free for the inputs before a tick, us.
const LEAST_ROOM_US: u64 = 4_000;
const MOST_ROOM_US: u64 = 15_000;
/// More messages of one client than this do not wait for the others.
const MOST_OF_ONE: usize = 2;
/// The room follows a longer run at once and gives back this part of itself with each shorter one.
const ROOM_FALLS_BY: u64 = 16;
/// Players that can run side by side.
const TWO_PLAYERS: usize = 2;

/// The messages that wait now.
#[derive(Debug, Clone, Copy)]
pub struct Waiting {
    /// Clients with a message.
    pub clients: usize,
    /// The messages of the client with the most.
    pub most_of_one: usize,
    /// The players of the world.
    pub players: usize,
}

/// How long the runs of the inputs take, and with it how long the messages may wait.
#[derive(Debug, Clone, Default)]
pub struct InputGather {
    run_us: u64,
}

impl InputGather {
    /// Until when the messages wait for those of other players, with the next tick at `tick_us`;
    /// `None` when they run now. All times are us of the loop's clock.
    pub fn hold_until(&self, now_us: u64, tick_us: u64, waiting: Waiting) -> Option<u64> {
        if waiting.players < TWO_PLAYERS
            || waiting.clients >= waiting.players
            || waiting.most_of_one > MOST_OF_ONE
        {
            return None;
        }
        let room = self.run_us.clamp(LEAST_ROOM_US, MOST_ROOM_US);
        let until = tick_us.saturating_sub(room);
        (now_us < until).then_some(until)
    }

    /// A run of the waiting messages took `took_us`.
    pub fn ran(&mut self, took_us: u64) {
        self.run_us = took_us.max(self.run_us - self.run_us / ROOM_FALLS_BY);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TICK_US: u64 = 1_000_000;
    const EARLY_US: u64 = TICK_US - 30_000;

    fn waiting(clients: usize, players: usize) -> Waiting {
        Waiting {
            clients,
            most_of_one: usize::from(clients > 0),
            players,
        }
    }

    #[test]
    fn a_player_alone_never_waits() {
        let gather = InputGather::default();
        assert_eq!(gather.hold_until(EARLY_US, TICK_US, waiting(1, 1)), None);
    }

    #[test]
    fn a_message_waits_for_the_other_players_until_shortly_before_the_tick() {
        let gather = InputGather::default();
        let until = TICK_US - LEAST_ROOM_US;
        assert_eq!(
            gather.hold_until(EARLY_US, TICK_US, waiting(1, 2)),
            Some(until)
        );
        assert_eq!(gather.hold_until(EARLY_US, TICK_US, waiting(2, 2)), None);
        assert_eq!(gather.hold_until(until, TICK_US, waiting(1, 2)), None);
        // A late tick holds nothing up.
        assert_eq!(gather.hold_until(TICK_US + 1, TICK_US, waiting(1, 2)), None);
    }

    #[test]
    fn a_client_with_a_backlog_does_not_wait() {
        let gather = InputGather::default();
        let backlog = Waiting {
            most_of_one: MOST_OF_ONE + 1,
            ..waiting(1, 3)
        };
        assert_eq!(gather.hold_until(EARLY_US, TICK_US, backlog), None);
    }

    #[test]
    fn long_runs_start_earlier_within_a_limit() {
        const LONG_US: u64 = 9_000;
        let mut gather = InputGather::default();
        gather.ran(LONG_US);
        let until = |gather: &InputGather| gather.hold_until(EARLY_US, TICK_US, waiting(1, 2));
        assert_eq!(until(&gather), Some(TICK_US - LONG_US));
        gather.ran(0);
        assert!(until(&gather) > Some(TICK_US - LONG_US), "it falls again");
        gather.ran(MOST_ROOM_US * 2);
        assert_eq!(until(&gather), Some(TICK_US - MOST_ROOM_US));
    }
}
