//! Bounded, model-independent curiosity candidate scheduling.
mod persistence;
mod research_request;
mod persistence_types;
mod scheduler;
mod types;

pub use persistence::*;
pub use research_request::*;
pub use persistence_types::*;
pub use scheduler::CuriosityScheduler;
pub use types::*;

#[cfg(test)]
mod tests {
    use super::*;
    include!("curiosity/tests.rs");
    include!("curiosity/research_request_tests.rs");
    include!("curiosity/persistence_tests.rs");
}
