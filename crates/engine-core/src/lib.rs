//! Platform-independent simulation timing and action input.

mod fixed_step;
mod input;
pub mod profile;

pub use fixed_step::{FixedStep, StepBatch};
pub use input::{ButtonEvent, ButtonState, Buttons};
