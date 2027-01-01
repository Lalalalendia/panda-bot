use super::*;
use crate::guard::policy::{Community, ListResult};
use crate::guard::{Coverage, MessageKey, Modes};
use panda_core::{Environment, Profile, Scope};

fn fixture() -> (Observation, Policy, AuthoritySnapshot, Community) {
    let scope = Scope {
        profile: Profile::Promo,
        environment: Environment::Test,
    };
    let community = Community {
        scope,
        chat_id: -100,
    };
    let o = Observation {
        key: ObservationKey {
            message: MessageKey {
                scope,
                chat_id: -100,
                message_id: 1,
            },
            update_id: 5,
            revision: 1,
        },
        sender: Sender::User(42),
        kind: MessageKind::Text,
        coverage: Coverage::Complete,
    };
    let p = Policy {
        scope,
        chat_id: -100,
        revision: 1,
        enabled: true,
        modes: Modes {
            link_word: Mode::Automatic,
            ..Modes::default()
        },
    };
    let a = AuthoritySnapshot {
        observation: o.key,
        policy_revision: p.revision,
        community_verified: true,
        actor_status: ActorStatus::VerifiedRegularUser,
        can_delete: true,
        within_delete_window: true,
    };
    (o, p, a, community)
}

fn bound<T>(o: Observation, p: Policy, value: T) -> Bound<T> {
    Bound {
        observation: o.key,
        policy_revision: p.revision,
        value,
    }
}

fn hit(o: Observation, p: Policy) -> filters::Assessment {
    filters::Assessment {
        status: filters::Status::Matched,
        signals: vec![Signal {
            observation: o.key,
            policy_revision: p.revision,
            finding: Finding {
                reason: Reason::ProhibitedLink,
                evidence: Evidence::ExplicitRule(1),
            },
        }],
    }
}

fn flood_hit() -> flood::Outcome {
    flood::Outcome::Counted(flood::Counts {
        category: flood::Category::Publication,
        burst: 5,
        sustained: 5,
        burst_exceeded: true,
        sustained_exceeded: false,
    })
}

#[test]
fn actual_filter_result_is_one_candidate_and_missing_check_blocks_it(
) -> Result<(), filters::ConfigError> {
    let (o, mut p, a, community) = fixture();
    let rules = filters::Rules::compile(
        community,
        1,
        &[filters::Rule {
            id: 1,
            pattern: filters::Pattern::Host("deny.example"),
            effect: filters::Effect::Deny,
        }],
    )?;
    let entities = [filters::Entity {
        offset: 0,
        length: 4,
        kind: filters::EntityKind::TextLink("https://deny.example"),
    }];
    let result = filters::assess(
        &rules,
        o,
        p,
        a,
        filters::Facts {
            observation: o.key,
            policy_revision: 1,
            text: "book",
            entities: &entities,
            list: ListResult::NoMatch,
            complete: true,
            original: true,
        },
    );
    let coordinated = coordinate(
        o,
        p,
        a,
        Inputs {
            links: Some(bound(o, p, &result)),
            ..Inputs::default()
        },
    );
    assert_eq!(
        coordinated.decision.disposition,
        Disposition::DeleteCandidate
    );
    assert_eq!(coordinated.decision.findings.len(), 1);
    assert!(coordinated.incomplete.is_empty());
    p.modes.flood = Mode::Automatic;
    let incomplete = coordinate(
        o,
        p,
        a,
        Inputs {
            links: Some(bound(o, p, &result)),
            ..Inputs::default()
        },
    );
    assert_eq!(incomplete.decision.disposition, Disposition::Review);
    assert_eq!(incomplete.incomplete, vec![Check::Flood]);
    Ok(())
}

#[test]
fn missing_enabled_detector_never_means_clean() {
    let (o, mut p, a, _) = fixture();
    assert_eq!(
        coordinate(o, p, a, Inputs::default()).decision.disposition,
        Disposition::Deferred
    );
    p.modes = Modes::default();
    assert_eq!(
        coordinate(o, p, a, Inputs::default()).decision.disposition,
        Disposition::NoSignal
    );
    p.modes.spam = Mode::Observe;
    let result = coordinate(o, p, a, Inputs::default());
    assert_eq!(result.incomplete, vec![Check::Spam]);
    assert_eq!(result.decision.disposition, Disposition::Deferred);
}

#[test]
fn partial_malformed_or_wrong_detector_signal_is_not_execution_candidate() {
    let (o, p, a, _) = fixture();
    let partial = filters::Assessment {
        status: filters::Status::Partial,
        ..hit(o, p)
    };
    assert_eq!(
        coordinate(
            o,
            p,
            a,
            Inputs {
                links: Some(bound(o, p, &partial)),
                ..Inputs::default()
            }
        )
        .decision
        .disposition,
        Disposition::Review
    );
    for reason in [
        Reason::RateExceeded,
        Reason::SpamPattern,
        Reason::RaidPattern,
    ] {
        let mut bad = hit(o, p);
        bad.signals[0].finding.reason = reason;
        let result = coordinate(
            o,
            p,
            a,
            Inputs {
                links: Some(bound(o, p, &bad)),
                ..Inputs::default()
            },
        );
        assert_eq!(result.incomplete, vec![Check::LinksAndWords]);
        assert_eq!(result.decision.disposition, Disposition::Deferred);
        assert!(result.decision.findings.is_empty());
    }
}

#[test]
fn warmup_replay_and_late_results_are_not_clear_results() {
    let (o, mut p, a, _) = fixture();
    p.modes.flood = Mode::Automatic;
    p.modes.repetition = Mode::Automatic;
    let links = hit(o, p);
    for flood in [
        flood::Outcome::Duplicate,
        flood::Outcome::WarmingUp,
        flood::Outcome::Late,
        flood::Outcome::AlbumMember,
    ] {
        for repetition in [
            repeat::Outcome::Duplicate,
            repeat::Outcome::WarmingUp,
            repeat::Outcome::Stale,
        ] {
            let result = coordinate(
                o,
                p,
                a,
                Inputs {
                    links: Some(bound(o, p, &links)),
                    flood: Some(bound(o, p, flood)),
                    repetition: Some(bound(o, p, repetition)),
                    ..Inputs::default()
                },
            );
            assert_eq!(result.incomplete, vec![Check::Flood, Check::Repetition]);
            assert_eq!(result.decision.disposition, Disposition::Review);
        }
    }
}

#[test]
fn callback_rate_result_cannot_be_relabelled_as_message_rate() {
    let (o, mut p, a, _) = fixture();
    p.modes.flood = Mode::Automatic;
    let links = hit(o, p);
    let flood = flood::Outcome::Counted(flood::Counts {
        category: flood::Category::Callback,
        burst: 10,
        sustained: 10,
        burst_exceeded: true,
        sustained_exceeded: true,
    });
    let result = coordinate(
        o,
        p,
        a,
        Inputs {
            links: Some(bound(o, p, &links)),
            flood: Some(bound(o, p, flood)),
            ..Inputs::default()
        },
    );
    assert_eq!(result.incomplete, vec![Check::Flood]);
    assert_eq!(result.decision.findings.len(), 1);
    assert_eq!(result.decision.disposition, Disposition::Review);
}

#[test]
fn observe_only_finding_does_not_escalate_but_missing_coverage_is_conservative() {
    let (o, mut p, a, _) = fixture();
    p.modes.flood = Mode::Observe;
    let links = hit(o, p);
    let result = coordinate(
        o,
        p,
        a,
        Inputs {
            links: Some(bound(o, p, &links)),
            flood: Some(bound(o, p, flood_hit())),
            ..Inputs::default()
        },
    );
    assert_eq!(result.decision.disposition, Disposition::DeleteCandidate);
    assert_eq!(result.decision.findings.len(), 2);
    let missing = coordinate(
        o,
        p,
        a,
        Inputs {
            links: Some(bound(o, p, &links)),
            ..Inputs::default()
        },
    );
    assert_eq!(missing.decision.disposition, Disposition::Review);
}

#[test]
fn actual_spam_combines_enabled_flood_and_link_once() -> Result<(), spam::ConfigError> {
    let (o, mut p, a, community) = fixture();
    p.modes.flood = Mode::Automatic;
    p.modes.spam = Mode::Automatic;
    let links = hit(o, p);
    let rules = spam::Rules::compile(
        spam::Settings {
            community,
            policy_revision: 1,
            min_families: 2,
            link_threshold: None,
            word_splitter: false,
        },
        &[],
    )?;
    let result = coordinate(
        o,
        p,
        a,
        Inputs {
            links: Some(bound(o, p, &links)),
            flood: Some(bound(o, p, flood_hit())),
            spam: Some(SpamInput {
                rules: &rules,
                facts: spam::Facts {
                    observation: o.key,
                    policy_revision: 1,
                    text: "book",
                    link_entities: 1,
                    origin: spam::Origin::Original,
                    list: ListResult::NoMatch,
                    approved_publication: false,
                    complete: true,
                },
            }),
            ..Inputs::default()
        },
    );
    assert!(result.incomplete.is_empty());
    assert_eq!(result.decision.disposition, Disposition::Review);
    assert_eq!(
        result
            .decision
            .findings
            .iter()
            .filter(|f| f.reason == Reason::SpamPattern)
            .count(),
        1
    );
    assert_eq!(result.decision.findings.len(), 3);
    Ok(())
}

#[test]
fn stale_observation_policy_and_revision_never_reuse_old_report() {
    let (o, p, a, _) = fixture();
    let links = hit(o, p);
    let old = bound(o, p, &links);
    let mut edit = o;
    edit.key.revision += 1;
    edit.kind = MessageKind::EditedText;
    let result = coordinate(
        edit,
        p,
        AuthoritySnapshot {
            observation: edit.key,
            ..a
        },
        Inputs {
            links: Some(old),
            ..Inputs::default()
        },
    );
    assert_eq!(result.incomplete, vec![Check::LinksAndWords]);
    assert_eq!(result.decision.disposition, Disposition::Deferred);
    let newer = Policy { revision: 2, ..p };
    let result = coordinate(
        o,
        newer,
        AuthoritySnapshot {
            policy_revision: 2,
            ..a
        },
        Inputs {
            links: Some(old),
            ..Inputs::default()
        },
    );
    assert_eq!(result.decision.disposition, Disposition::Deferred);
    let mut foreign = o;
    foreign.key.message.chat_id = -200;
    assert_eq!(
        coordinate(
            foreign,
            p,
            a,
            Inputs {
                links: Some(old),
                ..Inputs::default()
            }
        )
        .decision
        .disposition,
        Disposition::Deferred
    );
}

#[test]
fn required_newcomer_window_is_not_silently_skipped() {
    let (o, p, a, _) = fixture();
    let links = hit(o, p);
    let base = || Inputs {
        links: Some(bound(o, p, &links)),
        newcomer_links_required: true,
        ..Inputs::default()
    };
    let result = coordinate(o, p, a, base());
    assert_eq!(result.incomplete, vec![Check::NewcomerLinks]);
    assert_eq!(result.decision.disposition, Disposition::Review);
    let done = coordinate(
        o,
        p,
        a,
        Inputs {
            newcomer_links: Some(bound(o, p, newcomer::LinkOutcome::Off)),
            ..base()
        },
    );
    assert_eq!(done.decision.disposition, Disposition::DeleteCandidate);
    let duplicate = coordinate(
        o,
        p,
        a,
        Inputs {
            newcomer_links: Some(bound(o, p, newcomer::LinkOutcome::Signal(links.signals[0]))),
            ..base()
        },
    );
    assert_eq!(duplicate.decision.findings.len(), 1);
}

#[test]
fn missing_authority_and_disabled_or_exempt_policy_are_distinct() {
    let (o, p, a, _) = fixture();
    let links = hit(o, p);
    let inputs = || Inputs {
        links: Some(bound(o, p, &links)),
        ..Inputs::default()
    };
    let unknown = coordinate(
        o,
        p,
        AuthoritySnapshot {
            actor_status: ActorStatus::Uncertain,
            ..a
        },
        inputs(),
    );
    assert_eq!(unknown.incomplete, vec![Check::Authority]);
    assert_eq!(unknown.decision.disposition, Disposition::Review);
    let exempt = coordinate(
        o,
        p,
        AuthoritySnapshot {
            actor_status: ActorStatus::Exempt,
            ..a
        },
        inputs(),
    );
    assert_eq!(exempt.decision.disposition, Disposition::Ignored);
    assert_eq!(
        coordinate(
            o,
            Policy {
                enabled: false,
                ..p
            },
            a,
            inputs()
        )
        .decision
        .disposition,
        Disposition::Ignored
    );
    let foreign = coordinate(
        o,
        p,
        AuthoritySnapshot {
            community_verified: false,
            ..a
        },
        inputs(),
    );
    assert_eq!(foreign.decision.disposition, Disposition::Deferred);
}

#[test]
fn over_budget_result_defers_and_raid_remains_separate() {
    let (o, mut p, a, _) = fixture();
    p.modes.raid = Mode::Automatic;
    let links = hit(o, p);
    let good = coordinate(
        o,
        p,
        a,
        Inputs {
            links: Some(bound(o, p, &links)),
            ..Inputs::default()
        },
    );
    assert_eq!(good.decision.disposition, Disposition::DeleteCandidate);
    let oversized = filters::Assessment {
        signals: vec![links.signals[0]; MAX_SIGNALS + 1],
        ..links
    };
    let result = coordinate(
        o,
        p,
        a,
        Inputs {
            links: Some(bound(o, p, &oversized)),
            ..Inputs::default()
        },
    );
    assert_eq!(result.incomplete, vec![Check::LinksAndWords]);
    assert_eq!(result.decision.disposition, Disposition::Deferred);
}
