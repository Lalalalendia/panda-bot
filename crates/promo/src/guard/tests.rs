use super::*;
use panda_core::Environment;

fn fixture() -> (Observation, Policy, AuthoritySnapshot) {
    let scope = Scope {
        profile: Profile::Promo,
        environment: Environment::Test,
    };
    let observation = Observation {
        key: ObservationKey {
            message: MessageKey {
                scope,
                chat_id: -100,
                message_id: 1,
            },
            update_id: 10,
            revision: 1,
        },
        sender: Sender::User(42),
        kind: MessageKind::Text,
        coverage: Coverage::Complete,
    };
    let policy = Policy {
        scope,
        chat_id: -100,
        revision: 1,
        enabled: true,
        modes: Modes {
            spam: Mode::Automatic,
            flood: Mode::Automatic,
            scam: Mode::Automatic,
            repetition: Mode::Automatic,
            link_word: Mode::Automatic,
            raid: Mode::Automatic,
        },
    };
    let authority = AuthoritySnapshot {
        observation: observation.key,
        policy_revision: policy.revision,
        community_verified: true,
        actor_status: ActorStatus::VerifiedRegularUser,
        can_delete: true,
        within_delete_window: true,
    };
    (observation, policy, authority)
}

fn signal(o: Observation, p: Policy, reason: Reason, evidence: Evidence) -> Signal {
    Signal {
        observation: o.key,
        policy_revision: p.revision,
        finding: Finding { reason, evidence },
    }
}

fn link(o: Observation, p: Policy) -> Signal {
    signal(o, p, Reason::ProhibitedLink, Evidence::ExplicitRule(1))
}

#[test]
fn explicit_rule_is_only_a_candidate_and_multiple_signals_merge() {
    let (o, p, a) = fixture();
    let l = link(o, p);
    let word = signal(o, p, Reason::ProhibitedWord, Evidence::ExplicitRule(2));
    let one = decide(o, p, a, &[l, word, l]);
    assert_eq!(one.disposition, Disposition::DeleteCandidate);
    assert_eq!(one.findings.len(), 2);
    assert_eq!(one, decide(o, p, a, &[word, l]));
}

#[test]
fn uncertain_signal_prevents_automatic_action() {
    let (o, p, a) = fixture();
    for reason in [
        Reason::SpamPattern,
        Reason::RateExceeded,
        Reason::ScamIndicator,
        Reason::RepeatedContent,
        Reason::RaidPattern,
        Reason::ProhibitedLink,
    ] {
        let weak = signal(o, p, reason, Evidence::Heuristic);
        assert_eq!(
            decide(o, p, a, &[link(o, p), weak]).disposition,
            Disposition::Review
        );
    }
    let unsupported = signal(o, p, Reason::ScamIndicator, Evidence::ExplicitRule(2));
    assert_eq!(
        decide(o, p, a, &[unsupported]).disposition,
        Disposition::Review
    );
}

#[test]
fn modes_default_off_and_remain_independent() {
    let (o, mut p, a) = fixture();
    p.modes = Modes::default();
    let l = link(o, p);
    assert_eq!(decide(o, p, a, &[l]).disposition, Disposition::NoSignal);
    p.modes.link_word = Mode::Observe;
    assert_eq!(decide(o, p, a, &[l]).disposition, Disposition::Observe);
    p.modes.link_word = Mode::Review;
    assert_eq!(decide(o, p, a, &[l]).disposition, Disposition::Review);
    p.enabled = false;
    assert_eq!(decide(o, p, a, &[l]).disposition, Disposition::Ignored);
}

#[test]
fn foreign_scope_and_stale_authority_are_deferred() {
    let (o, p, a) = fixture();
    let l = link(o, p);
    let mut other = p;
    other.scope.environment = Environment::Production;
    assert_eq!(decide(o, other, a, &[l]).disposition, Disposition::Deferred);
    other = p;
    other.scope.profile = Profile::Admin;
    assert_eq!(decide(o, other, a, &[l]).disposition, Disposition::Deferred);
    other = p;
    other.chat_id = -101;
    assert_eq!(decide(o, other, a, &[l]).disposition, Disposition::Deferred);
    other = p;
    other.revision = 2;
    assert_eq!(decide(o, other, a, &[l]).disposition, Disposition::Deferred);
    let mut foreign = a;
    foreign.community_verified = false;
    assert_eq!(
        decide(o, p, foreign, &[l]).disposition,
        Disposition::Deferred
    );
}

#[test]
fn forged_or_foreign_signal_cannot_create_a_candidate() {
    let (o, p, a) = fixture();
    let l = link(o, p);
    let mut bad = l;
    bad.observation.message.chat_id = -200;
    assert_eq!(
        decide(o, p, a, &[l, bad]).disposition,
        Disposition::Deferred
    );
    bad = l;
    bad.observation.revision += 1;
    assert_eq!(
        decide(o, p, a, &[l, bad]).disposition,
        Disposition::Deferred
    );
    bad = l;
    bad.policy_revision += 1;
    assert_eq!(
        decide(o, p, a, &[l, bad]).disposition,
        Disposition::Deferred
    );
    bad = l;
    bad.finding.evidence = Evidence::ExplicitRule(0);
    assert_eq!(
        decide(o, p, a, &[l, bad]).disposition,
        Disposition::Deferred
    );
}

#[test]
fn exempt_unknown_and_non_user_senders_never_get_a_candidate() {
    let (mut o, p, mut a) = fixture();
    a.actor_status = ActorStatus::Exempt;
    assert_eq!(
        decide(o, p, a, &[link(o, p)]).disposition,
        Disposition::Ignored
    );
    a.actor_status = ActorStatus::Uncertain;
    assert_eq!(
        decide(o, p, a, &[link(o, p)]).disposition,
        Disposition::Review
    );
    a.actor_status = ActorStatus::VerifiedRegularUser;
    for sender in [
        Sender::Unknown,
        Sender::Bot(7),
        Sender::Chat(-50),
        Sender::User(0),
    ] {
        o.sender = sender;
        assert_eq!(
            decide(o, p, a, &[link(o, p)]).disposition,
            Disposition::Review
        );
    }
}

#[test]
fn missing_rights_expired_window_and_partial_coverage_require_review() {
    let (mut o, p, mut a) = fixture();
    a.can_delete = false;
    assert_eq!(
        decide(o, p, a, &[link(o, p)]).disposition,
        Disposition::Review
    );
    a.can_delete = true;
    a.within_delete_window = false;
    assert_eq!(
        decide(o, p, a, &[link(o, p)]).disposition,
        Disposition::Review
    );
    a.within_delete_window = true;
    o.coverage = Coverage::Partial;
    assert_eq!(decide(o, p, a, &[]).disposition, Disposition::Deferred);
    assert_eq!(
        decide(o, p, a, &[link(o, p)]).disposition,
        Disposition::Review
    );
}

#[test]
fn unsupported_forwarded_album_and_service_messages_are_not_deleted() {
    let (mut o, p, a) = fixture();
    for kind in [
        MessageKind::Unsupported,
        MessageKind::Forwarded,
        MessageKind::Album,
    ] {
        o.kind = kind;
        assert_eq!(
            decide(o, p, a, &[link(o, p)]).disposition,
            Disposition::Review
        );
    }
    o.kind = MessageKind::Service;
    assert_eq!(
        decide(o, p, a, &[link(o, p)]).disposition,
        Disposition::Ignored
    );
}

#[test]
fn replay_edit_and_policy_revision_have_distinct_semantics() {
    let (mut o, mut p, mut a) = fixture();
    let old_signal = link(o, p);
    let first = decide(o, p, a, &[old_signal]);
    o.key.update_id += 1;
    a.observation = o.key;
    let replay = decide(o, p, a, &[link(o, p)]);
    assert_eq!(first, replay);
    o.kind = MessageKind::EditedCaption;
    o.key.revision += 1;
    a.observation = o.key;
    assert_eq!(
        decide(o, p, a, &[old_signal]).disposition,
        Disposition::Deferred
    );
    let edit = decide(o, p, a, &[link(o, p)]);
    assert_ne!(edit.key, first.key);
    assert_eq!(edit.disposition, Disposition::DeleteCandidate);
    p.revision += 1;
    a.policy_revision = p.revision;
    assert_ne!(edit.key, decide(o, p, a, &[link(o, p)]).key);
}

#[test]
fn capacity_exceeded_is_not_an_automatic_action() {
    let (o, p, a) = fixture();
    let signals = vec![link(o, p); MAX_SIGNALS + 1];
    let result = decide(o, p, a, &signals);
    assert_eq!(result.disposition, Disposition::Deferred);
    assert!(result.findings.is_empty());
    assert_eq!(
        decide(o, p, a, &signals[..MAX_SIGNALS]).findings.len(),
        1
    );
}
