//! Bounded, model-independent curiosity candidate scheduling.
mod persistence;
mod scheduler;
mod types;

pub use persistence::*;
pub use scheduler::CuriosityScheduler;
pub use types::*;

#[cfg(test)]
mod tests {
    use super::*;
    include!("curiosity/tests.rs");
}
