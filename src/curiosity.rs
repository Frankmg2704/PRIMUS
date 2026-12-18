//! Bounded, model-independent curiosity candidate scheduling.
mod scheduler;
mod types;

pub use scheduler::CuriosityScheduler;
pub use types::*;

#[cfg(test)]
mod tests {
    use super::*;
    include!("curiosity/tests.rs");
}
