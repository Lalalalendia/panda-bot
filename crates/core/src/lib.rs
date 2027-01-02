//! Shared runtime. A binary is permanently bound to one profile.
pub mod commands;
pub mod delivery;
mod http_client;
pub mod inbox;
pub mod tor_delivery;
pub mod tor_http;
pub mod tor_inbox;
pub mod worker_gateway;

pub use panda_contracts::{Environment, Profile, Scope};
use std::ffi::OsString;
use std::process::ExitCode;

pub fn run(profile: Profile, mut args: impl Iterator<Item = OsString>) -> ExitCode {
    if args.next().is_some_and(|s| s == "--check") && args.next().is_none() {
        println!(
            "panda-{} {} offline",
            profile.name(),
            env!("CARGO_PKG_VERSION")
        );
        return ExitCode::SUCCESS;
    }
    eprintln!("Offline build. Use --check for the local profile check.");
    ExitCode::FAILURE
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cannot_override_profile_or_start_live() {
        for args in [vec![], vec!["--check", "--profile=admin"], vec!["--live"]] {
            assert_eq!(
                run(Profile::Tor, args.into_iter().map(OsString::from)),
                ExitCode::FAILURE
            );
        }
    }
}
