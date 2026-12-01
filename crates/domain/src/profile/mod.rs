//! Local, deterministic preparation of résumé text before any external AI call
//! (#270). Pure functions only: no I/O, no sender, no model. Masking lowers the
//! amount of personal data in a payload; it never guarantees complete removal.

pub mod masking;
pub mod minimal;
pub mod residual;
