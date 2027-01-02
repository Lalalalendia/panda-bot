use panda_core::{run, Profile};
use std::process::ExitCode;

#[cfg(unix)]
mod digest_once;

const PROFILE: Profile = Profile::Admin;

fn main() -> ExitCode {
    if !panda_admin::registry_valid() {
        return ExitCode::FAILURE;
    }
    #[cfg(unix)]
    if std::env::args_os().skip(1).eq(["--digest-test-once"]) {
        return digest_once::run();
    }
    run(PROFILE, std::env::args_os().skip(1))
}

#[test]
fn binary_is_bound_to_one_profile() {
    assert_eq!(PROFILE.name(), "admin");
}
