//! Offline central sharing rules; no personal-data store or network access.
mod governance;
mod lookup;
mod records;

pub use governance::*;
pub use lookup::*;
pub use records::*;

#[cfg(test)]
mod tests;
