use super::*;

const BOT: &str = "PandaTestBot";

#[test]
fn registry_matches_roadmap_and_names_are_unique_per_profile() {
    for (index, command) in COMMANDS.iter().enumerate() {
        assert!(command.registered());
        assert!(valid_name(command.name));
        assert!(!COMMANDS[..index]
            .iter()
            .any(|other| { other.profile == command.profile && other.name == command.name }));
        if command.group {
            assert_eq!(command.access, Access::Public);
            assert_eq!(command.profile, Profile::Tor);
        }
    }
}

#[test]
fn menu_and_dispatch_share_profile_context_and_current_policy() {
    for profile in [Profile::Tor, Profile::Admin, Profile::Promo] {
        for chat in [Chat::Private, Chat::Group] {
            for access in [
                Access::Public,
                Access::Bound,
                Access::Translator,
                Access::Administrator,
                Access::CommunityManager,
            ] {
                let allowed = |c: &Command| c.access == access;
                let output = menu(profile, chat, allowed);
                for command in COMMANDS.iter().filter(|c| c.profile == profile) {
                    let token = format!("/{}", command.name);
                    let displayed = output
                        .lines()
                        .any(|line| line.split_once(' ').is_some_and(|(name, _)| name == token));
                    assert_eq!(
                        displayed,
                        resolve(profile, chat, BOT, &token, allowed).is_ok()
                    );
                }
                if !output.is_empty() {
                    assert!(validate_text(&output).is_ok());
                }
            }
        }
    }
}

#[test]
fn guest_has_public_only_and_no_binding_is_created() {
    let allowed = |c: &Command| c.access == Access::Public;
    let output = menu(Profile::Tor, Chat::Private, allowed);
    for command in ["search", "new", "popular", "collections", "support"] {
        assert!(output.contains(&format!("/{command} ")));
    }
    assert_eq!(
        resolve(Profile::Tor, Chat::Private, BOT, "/library", allowed).err(),
        Some(CommandError::Denied)
    );
    assert_eq!(
        resolve(Profile::Tor, Chat::Private, BOT, "/start binding", allowed).err(),
        Some(CommandError::Denied)
    );
}

#[test]
fn stale_menu_cannot_authorize_direct_command() {
    assert!(menu(Profile::Admin, Chat::Private, |_| true).contains("/ci "));
    assert_eq!(
        resolve(Profile::Admin, Chat::Private, BOT, "/ci", |_| false).err(),
        Some(CommandError::Denied)
    );
    assert_eq!(
        resolve(Profile::Admin, Chat::Group, BOT, "/ci", |_| true).err(),
        Some(CommandError::Denied)
    );
    assert_eq!(
        resolve(Profile::Tor, Chat::Private, BOT, "/ci", |_| true).err(),
        Some(CommandError::Unknown)
    );
}

#[test]
fn bounded_unicode_query_and_exact_mention() {
    let input = "/search@pandatestbot Восхождение 🐉";
    let invocation = resolve(Profile::Tor, Chat::Group, BOT, input, |_| true);
    let selected = match invocation {
        Ok(Invocation::Feature { command, argument }) => Some((command.feature, argument)),
        _ => None,
    };
    assert_eq!(selected, Some(("F09", "Восхождение 🐉")));
    assert_eq!(
        resolve(Profile::Tor, Chat::Private, BOT, "/search@OtherBot", |_| {
            true
        })
        .err(),
        Some(CommandError::ForeignBot)
    );
    for malformed in [
        "/search@PandaTestBot@OtherBot",
        "/search\nbook",
        "/SEARCH",
        "search",
    ] {
        assert!(resolve(Profile::Tor, Chat::Private, BOT, malformed, |_| true).is_err());
    }
    let oversized = format!("/search {}", "🐉".repeat(129));
    assert_eq!(
        resolve(Profile::Tor, Chat::Private, BOT, &oversized, |_| true).err(),
        Some(CommandError::Invalid)
    );
    assert_eq!(
        resolve(Profile::Tor, Chat::Private, BOT, "/library extra", |_| true).err(),
        Some(CommandError::Invalid)
    );
}

#[test]
fn plaintext_is_bounded_without_truncating_or_interpreting_markup() {
    let literal = "Книга <A> & _B_ *C*";
    assert_eq!(validate_text(literal), Ok(literal));
    assert!(validate_text(&"🐉".repeat(2048)).is_ok());
    assert!(validate_text(&"🐉".repeat(2049)).is_err());
    assert!(validate_text("  ").is_err());
    assert!(validate_text("bad\rline").is_err());
    assert!(validate_text("line\nline").is_ok());
}

#[test]
fn shared_login_command_is_exact_and_never_public_or_cross_profile() {
    assert!(!Profile::Tor.owns("F57"));
    assert!(panda_contracts::shared_feature("F57"));
    let login = COMMANDS
        .iter()
        .find(|c| c.name == "login" && c.profile == Profile::Tor);
    assert!(login.is_some_and(Command::registered));
    if let Some(login) = login {
        let wrong = Command {
            profile: Profile::Admin,
            ..*login
        };
        assert!(!wrong.registered());
        let wrong = Command {
            group: true,
            ..*login
        };
        assert!(!wrong.registered());
        let wrong = Command {
            feature: "F59",
            ..*login
        };
        assert!(!wrong.registered());
    }
    assert!(resolve(Profile::Tor, Chat::Private, BOT, "/login", |_| true).is_ok());
    assert!(resolve(Profile::Tor, Chat::Group, BOT, "/login", |_| true).is_err());
    assert!(resolve(Profile::Tor, Chat::Private, BOT, "/login extra", |_| true).is_err());
    assert!(resolve(Profile::Tor, Chat::Private, BOT, "/login", |_| false).is_err());
    assert!(resolve(Profile::Admin, Chat::Private, BOT, "/login", |_| true).is_err());
}
