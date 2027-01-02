use super::*;
use panda_core::security::LoginStatus;

#[test]
fn login_status_is_bound_read_only_and_uses_canonical_site() -> Result<(), Error> {
    for status in [
        LoginStatus::Disabled,
        LoginStatus::Enabled {
            identity_revision: NonZeroU64::MIN,
        },
        LoginStatus::Unavailable,
    ] {
        let mut tor = Tor::new(bound(), ReadCommand::Login, Projection::Login(status));
        tor.run("/login")?;
        assert!(tor.answer()?.contains(status.description()));
        assert!(tor.answer()?.ends_with("https://tor.example/login"));
        assert!(!tor.answer()?.contains('?'));
    }
    let mut guest = Tor::new(
        Viewer::Guest,
        ReadCommand::Login,
        Projection::Login(LoginStatus::Disabled),
    );
    assert_eq!(guest.run("/login"), Err(Error::Mismatch));
    assert_eq!(guest.reads, 0);
    let mut tor = Tor::new(
        bound(),
        ReadCommand::Login,
        Projection::Login(LoginStatus::Disabled),
    );
    tor.allowed.clear();
    assert_eq!(tor.run("/login"), Err(Error::Denied));
    assert!(tor.staged.is_none());
    Ok(())
}
