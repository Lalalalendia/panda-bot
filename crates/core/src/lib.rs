//! Shared runtime. A binary is permanently bound to one profile.
pub mod audit;
pub mod commands;
pub mod security;
pub mod clock;
pub mod delivery;
mod http_client;
pub mod inbox;
pub mod tor_delivery;
#[cfg(unix)]
pub mod tor_digest;
pub mod tor_http;
pub mod tor_inbox;
pub mod worker_gateway;

pub use panda_contracts::{Environment, Profile, Scope};
use std::ffi::OsString;
use std::process::ExitCode;

#[cfg(unix)]
mod test_delivery;

pub fn run(profile: Profile, mut args: impl Iterator<Item = OsString>) -> ExitCode {
    let command = args.next();
    if args.next().is_some() {
        return ExitCode::FAILURE;
    }
    if command.as_ref().is_some_and(|s| s == "--check") {
        println!(
            "panda-{} {} offline",
            profile.name(),
            env!("CARGO_PKG_VERSION")
        );
        return ExitCode::SUCCESS;
    }
    #[cfg(unix)]
    if profile == Profile::Admin {
        if command.as_ref().is_some_and(|s| s == "--deliver-test-once") {
            return test_delivery::run();
        }
        if command.is_some_and(|s| s == "--poll-test-once") {
            return test_delivery::run_poll();
        }
    }
    eprintln!("Production disabled. Use --check for the local profile check.");
    ExitCode::FAILURE
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cannot_override_profile_or_start_live() {
        for args in [
            vec![],
            vec!["--check", "--profile=admin"],
            vec!["--live"],
            vec!["--deliver-test-once"],
            vec!["--poll-test-once"],
            vec!["--deliver-test-once", "--profile=admin"],
        ] {
            assert_eq!(
                run(Profile::Tor, args.into_iter().map(OsString::from)),
                ExitCode::FAILURE
            );
        }
    }
}
