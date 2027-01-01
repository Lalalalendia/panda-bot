use panda_promo::community::{
    verify_enrollment, ActorRole, BotRights, Capability, ChatKind, Denial, Enrollment, Evidence,
    Scope,
};

const NOW: u64 = 20;

fn fixture() -> (Enrollment, Evidence) {
    let scope = Scope {
        environment: 1,
        bot_id: 7,
        chat_id: -1_000_000_000_001,
    };
    (
        Enrollment {
            scope,
            account_id: 10,
            actor_id: 11,
            request_id: 12,
            issued_at: 10,
            expires_at: 30,
            explicitly_confirmed: true,
            already_consumed: false,
        },
        Evidence {
            scope,
            account_id: 10,
            actor_id: 11,
            request_id: 12,
            session_active: true,
            binding_active: true,
            actor_role: ActorRole::Administrator,
            kind: ChatKind::Group,
            rights: BotRights {
                administrator: true,
                send_messages: true,
                ..BotRights::default()
            },
            observed_at: 15,
            valid_until: 25,
        },
    )
}

#[test]
fn matching_group_allows_preview_not_moderation() -> Result<(), Denial> {
    let (request, evidence) = fixture();
    let candidate = verify_enrollment(&request, &evidence, None, NOW)?;
    assert_eq!(candidate.scope(), request.scope);
    assert!(candidate.supports(Capability::Showcase, NOW));
    assert!(!candidate.supports(Capability::Posting, NOW));
    assert!(!candidate.supports(Capability::RestrictMembers, NOW));
    assert!(!candidate.supports(Capability::DeleteMessages, NOW));
    Ok(())
}

#[test]
fn channel_posting_requires_its_own_right() -> Result<(), Denial> {
    let (request, mut evidence) = fixture();
    evidence.kind = ChatKind::Channel;
    let candidate = verify_enrollment(&request, &evidence, None, NOW)?;
    assert!(!candidate.supports(Capability::Posting, NOW));
    assert!(!candidate.supports(Capability::Showcase, NOW));
    evidence.rights.post_messages = true;
    evidence.rights.restrict_members = true;
    let candidate = verify_enrollment(&request, &evidence, None, NOW)?;
    assert!(candidate.supports(Capability::Posting, NOW));
    assert!(candidate.supports(Capability::Showcase, NOW));
    assert!(!candidate.supports(Capability::RestrictMembers, NOW));
    Ok(())
}

#[test]
fn partial_group_rights_are_independent() -> Result<(), Denial> {
    let (request, mut evidence) = fixture();
    evidence.kind = ChatKind::Supergroup;
    evidence.rights.delete_messages = true;
    evidence.rights.invite_users = true;
    let candidate = verify_enrollment(&request, &evidence, None, NOW)?;
    assert!(candidate.supports(Capability::DeleteMessages, NOW));
    assert!(candidate.supports(Capability::JoinRequests, NOW));
    assert!(!candidate.supports(Capability::RestrictMembers, NOW));
    Ok(())
}

#[test]
fn only_creator_or_administrator_can_enroll() {
    let (request, mut evidence) = fixture();
    for role in [
        ActorRole::Member,
        ActorRole::Restricted,
        ActorRole::Left,
        ActorRole::Banned,
        ActorRole::Unknown,
    ] {
        evidence.actor_role = role;
        assert_eq!(
            verify_enrollment(&request, &evidence, None, NOW),
            Err(Denial::ActorNotAdmin)
        );
    }
    evidence.actor_role = ActorRole::Creator;
    assert!(verify_enrollment(&request, &evidence, None, NOW).is_ok());
}

#[test]
fn bot_presence_does_not_prove_admin_rights() {
    let (request, mut evidence) = fixture();
    evidence.rights.administrator = false;
    assert_eq!(
        verify_enrollment(&request, &evidence, None, NOW),
        Err(Denial::BotNotAdmin)
    );
}

#[test]
fn account_session_and_binding_must_both_be_active() {
    let (request, evidence) = fixture();
    for (session_active, binding_active) in [(false, true), (true, false), (false, false)] {
        let facts = Evidence {
            session_active,
            binding_active,
            ..evidence
        };
        assert_eq!(
            verify_enrollment(&request, &facts, None, NOW),
            Err(Denial::Unauthorized)
        );
    }
}

#[test]
fn cross_scope_or_identity_evidence_is_rejected() {
    let (request, evidence) = fixture();
    for scope in [
        Scope {
            environment: 2,
            ..evidence.scope
        },
        Scope {
            bot_id: 8,
            ..evidence.scope
        },
        Scope {
            chat_id: -123,
            ..evidence.scope
        },
    ] {
        let facts = Evidence { scope, ..evidence };
        assert_eq!(
            verify_enrollment(&request, &facts, None, NOW),
            Err(Denial::ContextMismatch)
        );
    }
    for facts in [
        Evidence {
            actor_id: 42,
            ..evidence
        },
        Evidence {
            account_id: 42,
            ..evidence
        },
        Evidence {
            request_id: 42,
            ..evidence
        },
    ] {
        assert_eq!(
            verify_enrollment(&request, &facts, None, NOW),
            Err(Denial::ContextMismatch)
        );
    }
}

#[test]
fn no_confirmation_no_enrollment() {
    let (mut request, evidence) = fixture();
    request.explicitly_confirmed = false;
    assert_eq!(
        verify_enrollment(&request, &evidence, None, NOW),
        Err(Denial::Unconfirmed)
    );
}

#[test]
fn already_consumed_request_is_rejected() {
    let (mut request, evidence) = fixture();
    request.already_consumed = true;
    assert_eq!(
        verify_enrollment(&request, &evidence, None, NOW),
        Err(Denial::Replay)
    );
}

#[test]
fn expired_or_future_request_is_rejected() {
    let (request, evidence) = fixture();
    for now in [9, 30, 31] {
        assert_eq!(
            verify_enrollment(&request, &evidence, None, now),
            Err(Denial::Expired)
        );
    }
}

#[test]
fn stale_future_or_prechallenge_evidence_is_rejected() {
    let (request, evidence) = fixture();
    for facts in [
        Evidence {
            observed_at: 9,
            ..evidence
        },
        Evidence {
            observed_at: 21,
            ..evidence
        },
        Evidence {
            valid_until: NOW,
            ..evidence
        },
    ] {
        assert_eq!(
            verify_enrollment(&request, &facts, None, NOW),
            Err(Denial::StaleEvidence)
        );
    }
}

#[test]
fn existing_controller_is_not_overwritten() {
    let (request, evidence) = fixture();
    assert_eq!(
        verify_enrollment(&request, &evidence, Some(99), NOW),
        Err(Denial::ExistingController)
    );
    assert!(verify_enrollment(&request, &evidence, Some(request.account_id), NOW).is_ok());
}

#[test]
fn private_user_id_or_missing_scope_is_invalid() {
    let (request, evidence) = fixture();
    for scope in [
        Scope {
            chat_id: 11,
            ..request.scope
        },
        Scope {
            bot_id: 0,
            ..request.scope
        },
        Scope {
            environment: 0,
            ..request.scope
        },
    ] {
        let attempt = Enrollment { scope, ..request };
        assert_eq!(
            verify_enrollment(&attempt, &evidence, None, NOW),
            Err(Denial::InvalidIdentity)
        );
    }
}

#[test]
fn preview_expires_with_earliest_deadline() -> Result<(), Denial> {
    let (mut request, evidence) = fixture();
    let candidate = verify_enrollment(&request, &evidence, None, NOW)?;
    assert!(candidate.supports(Capability::Showcase, 24));
    assert!(!candidate.supports(Capability::Showcase, 25));
    request.expires_at = 22;
    let candidate = verify_enrollment(&request, &evidence, None, NOW)?;
    assert!(!candidate.supports(Capability::Showcase, 22));
    Ok(())
}
