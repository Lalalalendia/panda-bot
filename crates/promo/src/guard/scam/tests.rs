use super::*;
use crate::guard::policy::Community;
use crate::guard::{decide, Disposition, MessageKey, Modes};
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
    let observation = Observation {
        key: ObservationKey {
            message: MessageKey {
                scope,
                chat_id: -100,
                message_id: 1,
            },
            revision: 1,
            update_id: 10,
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
            scam: Mode::Automatic,
            ..Modes::default()
        },
    };
    let authority = AuthoritySnapshot {
        observation: observation.key,
        policy_revision: 1,
        community_verified: true,
        actor_status: ActorStatus::VerifiedRegularUser,
        can_delete: true,
        within_delete_window: true,
    };
    (observation, policy, authority, community)
}

fn compile(community: Community) -> Result<Rules, ConfigError> {
    Rules::compile(
        community,
        1,
        &[
            Rule {
                id: 1,
                pattern: Match::Host("book.example"),
                effect: Effect::Official,
            },
            Rule {
                id: 2,
                pattern: Match::Url("https://shared.example/Trap?key=Case"),
                effect: Effect::Deny,
            },
            Rule {
                id: 3,
                pattern: Match::Host("fraud.example"),
                effect: Effect::Deny,
            },
            Rule {
                id: 4,
                pattern: Match::Host("books.example"),
                effect: Effect::Allow,
            },
        ],
        &[OfficialAccount {
            id: 5,
            handle: "@book_admin",
            subject: Subject::User(99),
        }],
    )
}

fn facts<'a>(observation: Observation, links: &'a [Link<'a>]) -> Facts<'a> {
    Facts {
        observation: observation.key,
        policy_revision: 1,
        links,
        origin: Origin::Original,
        list: ListResult::NoMatch,
        approved_publication: false,
        complete: true,
        current_handle: None,
        incident: None,
        now: 100,
    }
}

fn link(target: &str) -> Link<'_> {
    Link {
        target,
        displayed_url: None,
    }
}

#[test]
fn normal_links_and_explicit_allowed_hosts_do_not_signal() -> Result<(), ConfigError> {
    let (o, p, a, c) = fixture();
    let rules = compile(c)?;
    let links = [
        link("https://book.example/chapter/1"),
        link("https://books.example/novels"),
        link("https://shared.example/other"),
        link("https://unrelated.example"),
        link("https://xn--e1afmkfd.example/"),
    ];
    let result = assess(&rules, o, p, a, facts(o, &links));
    assert_eq!(result.status, Status::NoSignal);
    assert!(result.complete());
    assert!(result.signals.is_empty());
    Ok(())
}

#[test]
fn deny_host_is_exact_and_url_preserves_case_port_query_and_scheme() -> Result<(), ConfigError> {
    let (o, p, a, c) = fixture();
    let rules = compile(c)?;
    for target in [
        "https://fraud.example.evil.example",
        "https://notfraud.example",
        "https://sub.fraud.example",
        "https://shared.example/trap?key=Case",
        "https://shared.example/Trap?key=case",
        "https://shared.example/Trap?key=Case#other",
        "https://shared.example:444/Trap?key=Case",
        "http://shared.example/Trap?key=Case",
    ] {
        let links = [link(target)];
        let result = assess(&rules, o, p, a, facts(o, &links));
        assert_eq!(result.status, Status::NoSignal);
    }
    for (target, id) in [
        ("HTTPS://SHARED.EXAMPLE:443/Trap?key=Case", 2),
        ("https://FRAUD.EXAMPLE./x", 3),
        ("http://fraud.example:8080/", 3),
    ] {
        let links = [link(target)];
        let result = assess(&rules, o, p, a, facts(o, &links));
        assert_eq!(result.indicators, vec![Indicator::DeniedAddress(id)]);
        assert_eq!(
            result.signals[0].finding.evidence,
            Evidence::ExplicitRule(id)
        );
        assert_eq!(
            decide(o, p, a, &result.signals).disposition,
            Disposition::Review
        );
    }
    Ok(())
}

#[test]
fn deceptive_anchor_and_exact_full_url_are_distinguished() -> Result<(), ConfigError> {
    let (o, p, a, c) = fixture();
    let rules = compile(c)?;
    let links = [Link {
        target: "https://unrelated.example",
        displayed_url: Some("book.example"),
    }];
    let result = assess(&rules, o, p, a, facts(o, &links));
    assert_eq!(result.indicators, vec![Indicator::DisplayMismatch]);
    let links = [Link {
        target: "https://book.example/chapter/2",
        displayed_url: Some("https://BOOK.EXAMPLE:443/chapter/1"),
    }];
    assert_eq!(
        assess(&rules, o, p, a, facts(o, &links)).indicators,
        vec![Indicator::DisplayMismatch]
    );
    let links = [Link {
        target: "https://book.example/chapter/2",
        displayed_url: Some("HTTPS://BOOK.EXAMPLE:443/chapter/2"),
    }];
    assert_eq!(
        assess(&rules, o, p, a, facts(o, &links)).status,
        Status::NoSignal
    );
    Ok(())
}

#[test]
fn similar_host_only_compares_against_explicit_official_hosts() -> Result<(), ConfigError> {
    let (o, p, a, c) = fixture();
    let rules = compile(c)?;
    for target in [
        "https://bo0k.example",
        "https://bok.example",
        "https://boook.example",
    ] {
        let links = [link(target)];
        let result = assess(&rules, o, p, a, facts(o, &links));
        // Short names below the configured comparison length are not scored.
        if target == "https://bok.example" {
            assert_eq!(result.status, Status::NoSignal);
        } else {
            assert_eq!(result.indicators, vec![Indicator::SimilarOfficialHost(1)]);
            assert_eq!(result.signals[0].finding.evidence, Evidence::Heuristic);
        }
    }
    let links = [link("https://books.example")];
    assert_eq!(
        assess(&rules, o, p, a, facts(o, &links)).status,
        Status::NoSignal
    );
    Ok(())
}

#[test]
fn malformed_or_unsupported_urls_are_never_safe_or_confirmed() -> Result<(), ConfigError> {
    let (o, p, a, c) = fixture();
    let rules = compile(c)?;
    for target in [
        "https://book.example@fraud.example",
        "https://book.example:65536/",
        "https://book.example:0/",
        "https://book.example\\@fraud.example/",
        "https://book.example/%",
        "https://book.example/%2e%2e/",
        "https://book.example/a/../b",
        "https://%62ook.example/",
        "https://книга.example/",
        "https://127.0.0.1/",
        "tg://resolve?domain=example",
        "https://-book.example/",
        "https://book..example/",
        "https://book.example/a b",
    ] {
        let links = [link(target)];
        let result = assess(&rules, o, p, a, facts(o, &links));
        assert_eq!(result.status, Status::Partial, "{target}");
        assert!(!result.complete());
        assert!(result.signals.is_empty());
    }
    Ok(())
}

#[test]
fn partial_coverage_downgrades_explicit_evidence() -> Result<(), ConfigError> {
    let (o, p, a, c) = fixture();
    let rules = compile(c)?;
    let links = [
        link("https://fraud.example"),
        link("https://book.example/%"),
    ];
    let result = assess(&rules, o, p, a, facts(o, &links));
    assert_eq!(result.status, Status::Partial);
    assert_eq!(result.indicators, vec![Indicator::DeniedAddress(3)]);
    assert_eq!(result.signals[0].finding.evidence, Evidence::Heuristic);
    Ok(())
}

#[test]
fn conflicting_allow_and_deny_rules_require_review() -> Result<(), ConfigError> {
    let (o, p, a, c) = fixture();
    let rules = Rules::compile(
        c,
        1,
        &[
            Rule {
                id: 1,
                pattern: Match::Host("shared.example"),
                effect: Effect::Allow,
            },
            Rule {
                id: 2,
                pattern: Match::Url("https://shared.example/trap"),
                effect: Effect::Deny,
            },
        ],
        &[],
    )?;
    let links = [link("https://shared.example/trap")];
    let result = assess(&rules, o, p, a, facts(o, &links));
    assert_eq!(result.status, Status::Partial);
    assert_eq!(result.indicators, vec![Indicator::ConflictingRule]);
    assert_eq!(result.signals[0].finding.evidence, Evidence::Heuristic);
    Ok(())
}

#[test]
fn quoted_warnings_do_not_attribute_identity_or_link_mismatch() -> Result<(), ConfigError> {
    let (mut o, p, a, c) = fixture();
    let rules = compile(c)?;
    let links = [Link {
        target: "https://fraud.example",
        displayed_url: Some("book.example"),
    }];
    let mut f = facts(o, &links);
    f.origin = Origin::QuotedOrForwarded;
    f.current_handle = Some("book_admin");
    let result = assess(&rules, o, p, a, f);
    assert_eq!(result.indicators, vec![Indicator::DeniedAddress(3)]);
    assert_eq!(result.signals[0].finding.evidence, Evidence::Heuristic);
    o.kind = MessageKind::Forwarded;
    f.origin = Origin::Original;
    assert_eq!(assess(&rules, o, p, a, f), result);
    Ok(())
}

#[test]
fn official_handles_require_current_typed_actor_identity() -> Result<(), ConfigError> {
    let (mut o, p, a, c) = fixture();
    let rules = compile(c)?;
    let mut f = facts(o, &[]);
    f.current_handle = Some("@BOOK_ADMIN");
    assert_eq!(
        assess(&rules, o, p, a, f).indicators,
        vec![Indicator::OfficialAccountMismatch(5)]
    );
    o.sender = Sender::User(99);
    assert_eq!(assess(&rules, o, p, a, f).status, Status::NoSignal);
    o.sender = Sender::Chat(-99);
    assert_eq!(
        assess(&rules, o, p, a, f).indicators,
        vec![Indicator::OfficialAccountMismatch(5)]
    );
    f.current_handle = Some("another_reader");
    assert_eq!(assess(&rules, o, p, a, f).status, Status::NoSignal);
    Ok(())
}

#[test]
fn incident_is_local_reviewed_current_and_revocable() -> Result<(), ConfigError> {
    let (o, p, a, c) = fixture();
    let rules = compile(c)?;
    let mut f = facts(o, &[]);
    let incident = Incident {
        id: 100,
        community: c,
        policy_revision: 1,
        subject: Subject::User(42),
        confirmed: true,
        revoked: false,
        expires_at: 101,
    };
    f.incident = Some(incident);
    assert_eq!(
        assess(&rules, o, p, a, f).indicators,
        vec![Indicator::ConfirmedLocalIncident(100)]
    );
    f.incident = Some(Incident {
        revoked: true,
        ..incident
    });
    assert_eq!(assess(&rules, o, p, a, f).status, Status::NoSignal);
    f.incident = Some(Incident {
        expires_at: 100,
        ..incident
    });
    assert_eq!(assess(&rules, o, p, a, f).status, Status::NoSignal);
    f.incident = Some(Incident {
        confirmed: false,
        ..incident
    });
    assert_eq!(assess(&rules, o, p, a, f).status, Status::NoSignal);
    f.incident = Some(Incident {
        subject: Subject::SenderChat(-42),
        ..incident
    });
    assert_eq!(assess(&rules, o, p, a, f).status, Status::Partial);
    f.incident = Some(Incident {
        policy_revision: 2,
        ..incident
    });
    assert_eq!(assess(&rules, o, p, a, f).status, Status::Partial);
    Ok(())
}

#[test]
fn independent_mode_exclusions_and_unknown_sources() -> Result<(), ConfigError> {
    let (mut o, mut p, mut a, c) = fixture();
    let rules = compile(c)?;
    let links = [link("https://fraud.example")];
    let mut f = facts(o, &links);
    p.modes.scam = Mode::Off;
    assert_eq!(assess(&rules, o, p, a, f).status, Status::Disabled);
    p.modes.scam = Mode::Observe;
    let result = assess(&rules, o, p, a, f);
    assert_eq!(
        decide(o, p, a, &result.signals).disposition,
        Disposition::Observe
    );
    p.modes.scam = Mode::Automatic;
    f.approved_publication = true;
    assert_eq!(assess(&rules, o, p, a, f).status, Status::Exempt);
    f.approved_publication = false;
    f.list = ListResult::Exempt;
    assert_eq!(assess(&rules, o, p, a, f).status, Status::Exempt);
    f.list = ListResult::Conflict;
    assert_eq!(assess(&rules, o, p, a, f).status, Status::Unavailable);
    f.list = ListResult::NoMatch;
    a.actor_status = ActorStatus::Uncertain;
    assert_eq!(assess(&rules, o, p, a, f).status, Status::Unavailable);
    a.actor_status = ActorStatus::VerifiedRegularUser;
    o.sender = Sender::Unknown;
    assert_eq!(assess(&rules, o, p, a, f).status, Status::Unavailable);
    o.sender = Sender::Bot(7);
    assert_eq!(assess(&rules, o, p, a, f).status, Status::Exempt);
    Ok(())
}

#[test]
fn old_revision_foreign_scope_and_incomplete_messages_are_unavailable() -> Result<(), ConfigError> {
    let (mut o, p, mut a, c) = fixture();
    let rules = compile(c)?;
    let links = [link("https://fraud.example")];
    let stale = facts(o, &links);
    o.key.revision += 1;
    o.kind = MessageKind::EditedCaption;
    a.observation = o.key;
    assert_eq!(assess(&rules, o, p, a, stale).status, Status::Unavailable);
    let mut f = facts(o, &links);
    assert_eq!(assess(&rules, o, p, a, f).status, Status::Review);
    f.policy_revision += 1;
    assert_eq!(assess(&rules, o, p, a, f).status, Status::Unavailable);
    f.policy_revision -= 1;
    o.coverage = Coverage::Partial;
    assert_eq!(assess(&rules, o, p, a, f).status, Status::Unavailable);
    o.coverage = Coverage::Complete;
    o.kind = MessageKind::Unsupported;
    assert_eq!(assess(&rules, o, p, a, f).status, Status::Unavailable);
    o.kind = MessageKind::Text;
    let foreign = Community { chat_id: -101, ..c };
    let other = compile(foreign)?;
    assert_eq!(assess(&other, o, p, a, f).status, Status::Unavailable);
    Ok(())
}

#[test]
fn deduplication_and_replay_keep_one_logical_decision() -> Result<(), ConfigError> {
    let (mut o, p, mut a, c) = fixture();
    let rules = compile(c)?;
    let links = [link("https://fraud.example"), link("https://fraud.example")];
    let first = assess(&rules, o, p, a, facts(o, &links));
    assert_eq!(first.signals.len(), 1);
    let first_decision = decide(o, p, a, &first.signals);
    o.key.update_id += 1;
    a.observation = o.key;
    let again = assess(&rules, o, p, a, facts(o, &links));
    assert_eq!(first.indicators, again.indicators);
    assert_eq!(first_decision, decide(o, p, a, &again.signals));
    Ok(())
}

#[test]
fn input_and_config_bounds_do_not_produce_evidence() -> Result<(), ConfigError> {
    let (o, p, a, c) = fixture();
    let rules = compile(c)?;
    let links = vec![link("https://fraud.example"); MAX_LINKS + 1];
    assert_eq!(
        assess(&rules, o, p, a, facts(o, &links)).status,
        Status::Unavailable
    );
    let oversized = format!("https://fraud.example/{}", "x".repeat(MAX_URL_BYTES));
    let links = [link(&oversized)];
    assert_eq!(
        assess(&rules, o, p, a, facts(o, &links)).status,
        Status::Partial
    );
    let rule = Rule {
        id: 1,
        pattern: Match::Host("fraud.example"),
        effect: Effect::Deny,
    };
    assert!(matches!(
        Rules::compile(c, 1, &vec![rule; MAX_RULES + 1], &[]),
        Err(ConfigError::Capacity)
    ));
    assert!(matches!(
        Rules::compile(c, 1, &[rule, rule], &[]),
        Err(ConfigError::DuplicateId)
    ));
    Ok(())
}

#[test]
fn copied_handle_validator_does_not_infer_identity_from_arbitrary_names() {
    assert_eq!(account_key("@Book_Admin").as_deref(), Some("book_admin"));
    for handle in [
        "@@Book_Admin",
        "ab",
        "1admin",
        "book admin",
        "книга",
        "book-admin",
    ] {
        assert!(account_key(handle).is_none());
    }
}

#[test]
fn scam_and_spam_share_one_reducer_decision() -> Result<(), ConfigError> {
    use crate::guard::spam;
    let (o, mut p, a, c) = fixture();
    let rules = compile(c)?;
    let links = [link("https://fraud.example")];
    let result = assess(&rules, o, p, a, facts(o, &links));
    p.modes.spam = Mode::Automatic;
    let settings = spam::Settings {
        community: c,
        policy_revision: 1,
        min_families: 2,
        link_threshold: Some(3),
        word_splitter: false,
    };
    let spam_rules = spam::Rules::compile(settings, &[]).map_err(|_| ConfigError::InvalidRule)?;
    let combined = spam::assess(
        &spam_rules,
        o,
        p,
        a,
        spam::Facts {
            observation: o.key,
            policy_revision: 1,
            text: "Test message",
            link_entities: 3,
            origin: spam::Origin::Original,
            list: ListResult::NoMatch,
            approved_publication: false,
            complete: true,
        },
        spam::Feed {
            signals: &result.signals,
            complete: result.complete(),
        },
    );
    assert_eq!(combined.status, spam::Status::Suspicious);
    assert_eq!(combined.decision.disposition, Disposition::Review);
    assert_eq!(combined.decision.findings.len(), 2);
    Ok(())
}
