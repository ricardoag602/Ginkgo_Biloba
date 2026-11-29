use std::collections::HashSet;
use std::hash::Hash;
use std::time::Duration;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ButtonState {
    Pressed,
    Released,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ButtonEvent<A> {
    pub action: A,
    pub state: ButtonState,
    /// Time recorded by the caller when the action changed.
    pub at: Duration,
}

/// Tracks logical action state and buffers transitions between simulation updates.
#[derive(Debug)]
pub struct Buttons<A> {
    held: HashSet<A>,
    pending: Vec<ButtonEvent<A>>,
}

impl<A> Default for Buttons<A> {
    fn default() -> Self {
        Self {
            held: HashSet::new(),
            pending: Vec::new(),
        }
    }
}

impl<A: Copy + Eq + Hash> Buttons<A> {
    /// Records an action transition. The caller supplies timestamps on a consistent timeline.
    pub fn set(&mut self, action: A, state: ButtonState, at: Duration) {
        let changed = match state {
            ButtonState::Pressed => self.held.insert(action),
            ButtonState::Released => self.held.remove(&action),
        };
        if changed {
            self.pending.push(ButtonEvent { action, state, at });
        }
    }

    pub fn is_pressed(&self, action: A) -> bool {
        self.held.contains(&action)
    }

    /// Consumes pending transitions in arrival order. Held state persists.
    pub fn drain_events(&mut self) -> impl Iterator<Item = ButtonEvent<A>> + '_ {
        self.pending.drain(..)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_a_tap_between_ticks_and_ignores_duplicate_press_events() {
        let mut buttons = Buttons::default();
        let press = Duration::from_millis(3);
        let release = Duration::from_millis(7);
        buttons.set("fire", ButtonState::Pressed, press);
        buttons.set("fire", ButtonState::Pressed, Duration::from_millis(5));
        buttons.set("fire", ButtonState::Released, release);

        assert!(!buttons.is_pressed("fire"));
        assert_eq!(
            buttons.drain_events().collect::<Vec<_>>(),
            [
                ButtonEvent {
                    action: "fire",
                    state: ButtonState::Pressed,
                    at: press,
                },
                ButtonEvent {
                    action: "fire",
                    state: ButtonState::Released,
                    at: release,
                },
            ]
        );
        assert_eq!(buttons.drain_events().count(), 0);
    }
}
