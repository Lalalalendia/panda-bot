//! Guard ingress over committed Core updates; no polling or dispatch.
mod decode;
mod evaluate;
mod types;

pub use decode::decode;
pub use evaluate::*;
pub use types::*;

#[cfg(test)]
mod tests;
