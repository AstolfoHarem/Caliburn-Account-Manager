//! Cuts clips and makes new ones of them. The account manager starts this in a program of its own while somebody edits, so it never gets in the way of recording.
pub mod board;
pub mod desk;
pub mod make;
pub mod mixer;
pub mod movie;
pub mod paper;
pub mod plan;
pub mod stage;
#[cfg(test)]
mod tests;
