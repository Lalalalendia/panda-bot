//! Offline central sharing rules; no personal-data store or network access.
mod governance;
mod records;
mod lookup;

pub use governance::*;
pub use records::*;
pub use lookup::*;

#[cfg(test)]
mod tests;
