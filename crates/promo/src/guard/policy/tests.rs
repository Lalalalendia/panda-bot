use super::*;
use panda_core::{Environment, Profile, Scope};

const CAPS: &[Capability] = &[
    Capability::View,
    Capability::Configure,
    Capability::ManageLists,
    Capability::ReviewShared,
    Capability::Warn,
    Capability::Delete,
    Capability::Mute,
    Capability::Kick,
    Capability::TemporaryBan,
    Capability::PermanentBan,
    Capability::BanWithHistory,
    Capability::Restore,
];

fn rights() -> Rights {
    Rights {
        send: true,
        delete: true,
        restrict: true,
    }
}

fn fixture() -> (Current, AccessRequest, Grant<'static>) {
    let community = Community {
        scope: Scope {
            profile: Profile::Promo,
            environment: Environment::Test,
        },
        chat_id: -100,
    };
    let current = Current {
        community,
        policy_revision: 10,
        grant_revision: 20,
        now: 1000,
        connected: true,
        enabled: true,
    };
    let request = AccessRequest {
        community,
        actor: Subject::User(42),
        policy_revision: 10,
        grant_revision: 20,
        capability: Capability::Delete,
    };
    let grant = Grant {
        community,
        actor: request.actor,
        policy_revision: 10,
        grant_revision: 20,
        observed_at: 990,
        valid_until: 1010,
        role: Role::Owner,
        capabilities: CAPS,
        telegram_status: TelegramStatus::Administrator,
        rights: rights(),
    };
    (current, request, grant)
}

#[test]
fn explicit_capability_and_role_are_both_required() {
    let (c, mut r, mut g) = fixture();
    assert_eq!(authorize(r, g, c), Ok(()));
    g.role = Role::ReadOnly;
    assert_eq!(authorize(r, g, c), Err(AccessError::MissingCapability));
    r.capability = Capability::View;
    assert_eq!(authorize(r, g, c), Ok(()));
    r.capability = Capability::Configure;
    g.role = Role::Moderator;
    assert_eq!(authorize(r, g, c), Err(AccessError::MissingCapability));
    g.role = Role::Configurator;
    assert_eq!(authorize(r, g, c), Ok(()));
    g.capabilities = &[Capability::View];
    assert_eq!(authorize(r, g, c), Err(AccessError::MissingCapability));
}

#[test]
fn exact_scope_actor_and_versions_are_required() {
    let (mut c, mut r, g) = fixture();
    r.community.chat_id = -101;
    assert_eq!(authorize(r, g, c), Err(AccessError::WrongScope));
    r.community = c.community;
    r.community.scope.environment = Environment::Production;
    assert_eq!(authorize(r, g, c), Err(AccessError::WrongScope));
    r.community = c.community;
    r.community.scope.profile = Profile::Admin;
    assert_eq!(authorize(r, g, c), Err(AccessError::WrongScope));
    r.community = c.community;
    for actor in [
        Subject::Unknown,
        Subject::SenderChat(-42),
        Subject::User(43),
    ] {
        r.actor = actor;
        assert_eq!(authorize(r, g, c), Err(AccessError::UnverifiedActor));
    }
    r.actor = g.actor;
    c.grant_revision += 1;
    assert_eq!(authorize(r, g, c), Err(AccessError::Stale));
    c.grant_revision -= 1;
    c.policy_revision += 1;
    assert_eq!(authorize(r, g, c), Err(AccessError::Stale));
}

#[test]
fn stale_revoked_paused_and_missing_rights_do_not_authorize() {
    let (mut c, mut r, mut g) = fixture();
    c.now = g.valid_until;
    assert_eq!(authorize(r, g, c), Err(AccessError::Stale));
    c.now = 1000;
    g.observed_at = 1001;
    assert_eq!(authorize(r, g, c), Err(AccessError::Stale));
    g.observed_at = 990;
    c.connected = false;
    assert_eq!(authorize(r, g, c), Err(AccessError::Disconnected));
    c.connected = true;
    c.enabled = false;
    assert_eq!(authorize(r, g, c), Err(AccessError::Paused));
    r.capability = Capability::Configure;
    assert_eq!(authorize(r, g, c), Ok(()));
    c.enabled = true;
    r.capability = Capability::Delete;
    g.rights.delete = false;
    assert_eq!(authorize(r, g, c), Err(AccessError::MissingTelegramRights));
    g.rights = rights();
    g.telegram_status = TelegramStatus::Member;
    assert_eq!(authorize(r, g, c), Err(AccessError::MissingTelegramRights));
}

fn entry(c: Current, subject: Subject, effect: ListEffect) -> ListEntry {
    ListEntry {
        community: c.community,
        subject,
        check: Check::Captcha,
        effect,
        entry_id: 1,
        revision: 1,
        reason_id: 1,
        active_from: 900,
        expires_at: Some(1100),
        revoked: false,
    }
}

fn snapshot(c: Current, entries: &[ListEntry]) -> ListSnapshot<'_> {
    ListSnapshot {
        community: c.community,
        policy_revision: c.policy_revision,
        observed_at: 990,
        valid_until: 1010,
        complete: true,
        entries,
    }
}

#[test]
fn exemptions_are_check_and_subject_specific() {
    let (c, _, _) = fixture();
    let user = Subject::User(7);
    let entries = [entry(c, user, ListEffect::Allow)];
    let s = snapshot(c, &entries);
    assert_eq!(
        evaluate_list(user, Check::Captcha, s, c),
        ListResult::Exempt
    );
    assert_eq!(evaluate_list(user, Check::Flood, s, c), ListResult::NoMatch);
    assert_eq!(
        evaluate_list(Subject::SenderChat(-7), Check::Captcha, s, c),
        ListResult::NoMatch
    );
    assert_eq!(
        evaluate_list(Subject::Unknown, Check::Captcha, s, c),
        ListResult::Unavailable
    );
}

#[test]
fn list_conflict_is_never_an_automatic_sanction() {
    let (c, _, _) = fixture();
    let user = Subject::User(7);
    let allow = entry(c, user, ListEffect::Allow);
    let deny = ListEntry {
        entry_id: 2,
        ..entry(c, user, ListEffect::Deny)
    };
    let entries = [allow, deny];
    assert_eq!(
        evaluate_list(user, Check::Captcha, snapshot(c, &entries), c),
        ListResult::Conflict
    );
    let entries = [deny];
    assert_eq!(
        evaluate_list(user, Check::Captcha, snapshot(c, &entries), c),
        ListResult::DenyRule
    );
}

#[test]
fn expired_revoked_and_future_entries_have_no_effect() {
    let (c, _, _) = fixture();
    let user = Subject::User(7);
    let base = entry(c, user, ListEffect::Deny);
    let entries = [
        ListEntry {
            expires_at: Some(c.now),
            ..base
        },
        ListEntry {
            entry_id: 2,
            revoked: true,
            ..base
        },
        ListEntry {
            entry_id: 3,
            active_from: c.now + 1,
            ..base
        },
    ];
    assert_eq!(
        evaluate_list(user, Check::Captcha, snapshot(c, &entries), c),
        ListResult::NoMatch
    );
}

#[test]
fn foreign_incomplete_stale_and_oversized_lists_are_unavailable() {
    let (c, _, _) = fixture();
    let user = Subject::User(7);
    let mut foreign = entry(c, user, ListEffect::Allow);
    foreign.community.chat_id = -101;
    let entries = [foreign];
    assert_eq!(
        evaluate_list(user, Check::Captcha, snapshot(c, &entries), c),
        ListResult::Unavailable
    );
    let mut s = snapshot(c, &[]);
    s.complete = false;
    assert_eq!(
        evaluate_list(user, Check::Captcha, s, c),
        ListResult::Unavailable
    );
    s.complete = true;
    s.policy_revision += 1;
    assert_eq!(
        evaluate_list(user, Check::Captcha, s, c),
        ListResult::Unavailable
    );
    let entries = vec![entry(c, user, ListEffect::Allow); MAX_LIST_ENTRIES + 1];
    assert_eq!(
        evaluate_list(user, Check::Captcha, snapshot(c, &entries), c),
        ListResult::Unavailable
    );
}

fn sanction(c: Current, mut access: AccessRequest, action: Action) -> (Intent, TargetFacts) {
    access.capability = action.capability();
    let user = Subject::User(7);
    let intent = Intent {
        access,
        case_id: 1,
        intent_id: 2,
        reason_id: 3,
        target: user,
        target_revision: 4,
        action,
    };
    let target = TargetFacts {
        community: c.community,
        subject: user,
        revision: 4,
        observed_at: 990,
        valid_until: 1010,
        state: MemberState::Regular,
        existing: ExistingSanction::None,
        message: Some(MessageFacts {
            message_id: 8,
            revision: 9,
            author: user,
            within_delete_window: true,
        }),
        bot_rights: rights(),
    };
    (intent, target)
}

#[test]
fn deletion_requires_exact_message_and_fresh_bot_rights() {
    let (c, r, g) = fixture();
    let (i, mut t) = sanction(
        c,
        r,
        Action::Delete {
            message_id: 8,
            revision: 9,
        },
    );
    assert_eq!(validate_intent(i, g, c, t), Ok(()));
    t.bot_rights.delete = false;
    assert_eq!(
        validate_intent(i, g, c, t),
        Err(ActionError::MissingBotRights)
    );
    t.bot_rights = rights();
    if let Some(message) = &mut t.message {
        message.revision += 1;
    }
    assert_eq!(validate_intent(i, g, c, t), Err(ActionError::StaleTarget));
    if let Some(message) = &mut t.message {
        message.revision -= 1;
        message.within_delete_window = false;
    }
    assert_eq!(validate_intent(i, g, c, t), Err(ActionError::StaleTarget));
}

#[test]
fn administrator_external_sanction_and_stale_target_are_protected() {
    let (c, r, g) = fixture();
    let (i, mut t) = sanction(c, r, Action::Mute { until: 1500 });
    t.state = MemberState::Administrator;
    assert_eq!(validate_intent(i, g, c, t), Err(ActionError::UnsafeTarget));
    t.state = MemberState::Regular;
    t.existing = ExistingSanction::External;
    assert_eq!(validate_intent(i, g, c, t), Err(ActionError::UnsafeTarget));
    t.existing = ExistingSanction::None;
    t.revision += 1;
    assert_eq!(validate_intent(i, g, c, t), Err(ActionError::StaleTarget));
}

#[test]
fn temporary_sanctions_cannot_become_indefinite() {
    let (c, r, g) = fixture();
    for until in [
        c.now - 1,
        c.now,
        c.now + 29,
        c.now + 30,
        c.now + 366 * 86400 + 1,
    ] {
        let (i, t) = sanction(c, r, Action::Mute { until });
        assert_eq!(
            validate_intent(i, g, c, t),
            Err(ActionError::UnsafeDuration)
        );
    }
    for until in [c.now + 31, c.now + 366 * 86400] {
        let (i, t) = sanction(c, r, Action::Mute { until });
        assert_eq!(validate_intent(i, g, c, t), Ok(()));
        let (i, t) = sanction(
            c,
            r,
            Action::Ban {
                duration: BanDuration::Until(until),
                revoke_history: false,
            },
        );
        assert_eq!(validate_intent(i, g, c, t), Ok(()));
    }
}

#[test]
fn kick_permanent_and_history_revocation_remain_manual() {
    let (c, r, mut g) = fixture();
    for action in [
        Action::Kick,
        Action::Ban {
            duration: BanDuration::Permanent,
            revoke_history: false,
        },
        Action::Ban {
            duration: BanDuration::Until(1500),
            revoke_history: true,
        },
    ] {
        let (i, t) = sanction(c, r, action);
        assert_eq!(validate_intent(i, g, c, t), Err(ActionError::ManualOnly));
    }
    g.capabilities = &[Capability::TemporaryBan];
    let (i, t) = sanction(
        c,
        r,
        Action::Ban {
            duration: BanDuration::Until(1500),
            revoke_history: true,
        },
    );
    assert_eq!(
        validate_intent(i, g, c, t),
        Err(ActionError::Access(AccessError::MissingCapability))
    );
}

#[test]
fn restore_checks_exact_local_sanction_and_never_grants_new_permissions() {
    let (c, r, g) = fixture();
    let (i, mut t) = sanction(
        c,
        r,
        Action::Restore {
            sanction_id: 5,
            kind: SanctionKind::Ban,
        },
    );
    t.state = MemberState::Banned;
    t.existing = ExistingSanction::External;
    assert_eq!(validate_intent(i, g, c, t), Err(ActionError::UnsafeTarget));
    t.existing = ExistingSanction::Local {
        id: 6,
        kind: SanctionKind::Ban,
    };
    assert_eq!(validate_intent(i, g, c, t), Err(ActionError::UnsafeTarget));
    t.existing = ExistingSanction::Local {
        id: 5,
        kind: SanctionKind::Ban,
    };
    assert_eq!(validate_intent(i, g, c, t), Err(ActionError::ManualOnly));
}

#[test]
fn intent_cannot_use_another_capability_or_target_the_operator() {
    let (c, r, g) = fixture();
    let (mut i, mut t) = sanction(c, r, Action::Warn);
    i.access.capability = Capability::View;
    assert_eq!(validate_intent(i, g, c, t), Err(ActionError::InvalidIntent));
    i.access.capability = Capability::Warn;
    i.target = i.access.actor;
    t.subject = i.target;
    assert_eq!(validate_intent(i, g, c, t), Err(ActionError::InvalidIntent));
}
