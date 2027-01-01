use panda_core::{run, Profile};
use std::process::ExitCode;

const PROFILE: Profile = Profile::Promo;

fn main() -> ExitCode {
    run(PROFILE, std::env::args_os().skip(1))
}

#[test]
fn binary_is_bound_to_one_profile() {
    assert_eq!(PROFILE.name(), "promo");
}
