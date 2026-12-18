//! Bounded, model-independent curiosity candidate scheduling.
mod persistence;
mod persistence_types;
mod question_generation;
mod research_request;
mod scheduler;
mod types;

pub use persistence::*;
pub use persistence_types::*;
pub use question_generation::{
    generate_curiosity_questions, QuestionGenerationPolicy, QuestionGenerationReport,
};
pub use research_request::*;
pub use scheduler::CuriosityScheduler;
pub use types::*;

#[cfg(test)]
mod tests {
    use super::*;
    include!("curiosity/tests.rs");
    include!("curiosity/research_request_tests.rs");
    include!("curiosity/research_request_persistence_tests.rs");
    include!("curiosity/persistence_tests.rs");
}
