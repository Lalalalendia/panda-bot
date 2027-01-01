use super::*;
use crate::guard::policy::{
    AccessRequest, Capability, Current, Grant, Rights, Role, Subject, TelegramStatus,
};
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

fn rule(id: u64, pattern: Pattern<'_>) -> Rule<'_> {
    Rule {
        id,
        pattern,
        effect: Effect::Deny,
    }
}

fn except<'a>(id: u64, deny: u64, pattern: Pattern<'a>) -> Rule<'a> {
    Rule {
        id,
        pattern,
        effect: Effect::Except(deny),
    }
}

fn facts<'a>(o: Observation, text: &'a str, entities: &'a [Entity<'a>]) -> Facts<'a> {
    Facts {
        observation: o.key,
        policy_revision: 1,
        text,
        entities,
        list: ListResult::NoMatch,
        complete: true,
        original: true,
    }
}

fn inspect(rules: &Rules, target: &str) -> Assessment {
    let (o, p, a, _) = fixture();
    let entities = [Entity {
        offset: 0,
        length: 4,
        kind: EntityKind::TextLink(target),
    }];
    assess(rules, o, p, a, facts(o, "book", &entities))
}

fn ids(result: &Assessment) -> Vec<u64> {
    result
        .signals
        .iter()
        .filter_map(|s| match s.finding.evidence {
            Evidence::ExplicitRule(id) => Some(id),
            Evidence::Heuristic => None,
        })
        .collect()
}

#[test]
fn exact_host_domain_and_subdomain_are_distinct() -> Result<(), ConfigError> {
    let (_, _, _, c) = fixture();
    let rules = Rules::compile(
        c,
        1,
        &[
            rule(1, Pattern::Host("book.example")),
            rule(2, Pattern::Domain("tree.example")),
            rule(3, Pattern::Subdomains("sub.example")),
        ],
    )?;
    for (url, expected) in [
        ("https://BOOK.example./a", vec![1]),
        ("https://a.book.example/", vec![]),
        ("https://notbook.example/", vec![]),
        ("https://book.example.other.example/", vec![]),
        ("https://tree.example/", vec![2]),
        ("https://a.b.tree.example/", vec![2]),
        ("https://sub.example/", vec![]),
        ("https://a.sub.example/", vec![3]),
        ("https://notsub.example/", vec![]),
    ] {
        assert_eq!(ids(&inspect(&rules, url)), expected);
    }
    Ok(())
}

#[test]
fn explicit_narrow_exception_only_overrides_its_own_deny() -> Result<(), ConfigError> {
    let (_, _, _, c) = fixture();
    let rules = Rules::compile(
        c,
        1,
        &[
            rule(1, Pattern::Domain("book.example")),
            except(2, 1, Pattern::Url("https://book.example/Allowed?x=Case")),
            rule(3, Pattern::Host("sub.book.example")),
            except(4, 1, Pattern::Host("sub.book.example")),
        ],
    )?;
    assert_eq!(
        inspect(&rules, "https://book.example/Allowed?x=Case").status,
        Status::NoSignal
    );
    for url in [
        "https://book.example/allowed?x=Case",
        "https://book.example/Allowed?x=case",
        "https://book.example:444/Allowed?x=Case",
        "http://book.example/Allowed?x=Case",
    ] {
        assert_eq!(ids(&inspect(&rules, url)), vec![1]);
    }
    assert_eq!(ids(&inspect(&rules, "https://sub.book.example/")), vec![3]);
    Ok(())
}

#[test]
fn invalid_or_equal_scope_exceptions_cannot_compile() {
    let (_, _, _, c) = fixture();
    for exception in [
        except(2, 1, Pattern::Domain("book.example")),
        except(2, 1, Pattern::Host("other.example")),
        except(2, 99, Pattern::Host("book.example")),
        except(
            2,
            1,
            Pattern::Word {
                text: "book",
                mode: WordMode::WholeWord,
            },
        ),
    ] {
        assert!(matches!(
            Rules::compile(c, 1, &[rule(1, Pattern::Domain("book.example")), exception]),
            Err(ConfigError::Conflict)
        ));
    }
}

#[test]
fn utf16_hidden_target_not_displayed_text_is_checked() -> Result<(), ConfigError> {
    let (o, p, a, c) = fixture();
    let rules = Rules::compile(c, 1, &[rule(1, Pattern::Host("deny.example"))])?;
    let text = "📚 читать";
    let entities = [
        Entity {
            offset: 0,
            length: 9,
            kind: EntityKind::Other,
        },
        Entity {
            offset: 3,
            length: 6,
            kind: EntityKind::TextLink("https://deny.example"),
        },
    ];
    let result = assess(&rules, o, p, a, facts(o, text, &entities));
    assert_eq!(ids(&result), vec![1]);
    assert_eq!(
        decide(o, p, a, &result.signals).disposition,
        Disposition::DeleteCandidate
    );
    let links = [Entity {
        offset: 3,
        length: 20,
        kind: EntityKind::Url,
    }];
    let result = assess(&rules, o, p, a, facts(o, "📚 https://deny.example", &links));
    assert_eq!(ids(&result), vec![1]);
    Ok(())
}

#[test]
fn invalid_offsets_overlapping_links_and_unknown_entities_fail_closed() -> Result<(), ConfigError> {
    let (o, p, a, c) = fixture();
    let rules = Rules::compile(c, 1, &[rule(1, Pattern::Host("deny.example"))])?;
    for e in [
        Entity {
            offset: 1,
            length: 1,
            kind: EntityKind::Url,
        },
        Entity {
            offset: usize::MAX,
            length: 2,
            kind: EntityKind::Url,
        },
        Entity {
            offset: 0,
            length: 0,
            kind: EntityKind::Url,
        },
        Entity {
            offset: 0,
            length: 99,
            kind: EntityKind::Url,
        },
        Entity {
            offset: 0,
            length: 2,
            kind: EntityKind::Unsupported,
        },
    ] {
        let entities = [e];
        assert_eq!(
            assess(&rules, o, p, a, facts(o, "📚 book", &entities)).status,
            Status::Unavailable
        );
    }
    let entity = Entity {
        offset: 3,
        length: 4,
        kind: EntityKind::TextLink("https://deny.example"),
    };
    assert_eq!(
        assess(&rules, o, p, a, facts(o, "📚 book", &[entity, entity])).status,
        Status::Unavailable
    );
    Ok(())
}

#[test]
fn unsupported_urls_and_unvalidated_idna_downgrade_all_evidence() -> Result<(), ConfigError> {
    let (o, p, a, c) = fixture();
    let rules = Rules::compile(c, 1, &[rule(1, Pattern::Host("deny.example"))])?;
    for url in [
        "https://книга.example/",
        "https://xn--e1afmkfd.example/",
        "https://a.example@deny.example",
        "deny.example",
        "https://deny.example/%",
    ] {
        let result = inspect(&rules, url);
        assert_eq!(result.status, Status::Partial);
        assert!(!result.complete());
        assert!(result.signals.is_empty());
    }
    let entities = [
        Entity {
            offset: 0,
            length: 4,
            kind: EntityKind::TextLink("https://deny.example"),
        },
        Entity {
            offset: 5,
            length: 4,
            kind: EntityKind::TextLink("https://книга.example"),
        },
    ];
    let result = assess(&rules, o, p, a, facts(o, "book next", &entities));
    assert_eq!(result.status, Status::Partial);
    assert_eq!(result.signals[0].finding.evidence, Evidence::Heuristic);
    assert_eq!(
        decide(o, p, a, &result.signals).disposition,
        Disposition::Review
    );
    Ok(())
}

#[test]
fn whole_words_do_not_match_inside_other_words_or_combining_sequences() -> Result<(), ConfigError> {
    let (o, p, a, c) = fixture();
    let rules = Rules::compile(
        c,
        1,
        &[rule(
            1,
            Pattern::Word {
                text: "кот",
                mode: WordMode::WholeWord,
            },
        )],
    )?;
    for text in ["котёнок", "скот", "кот_1", "кот\u{0301}", "КОТ", "кот猫"]
    {
        assert_eq!(
            assess(&rules, o, p, a, facts(o, text, &[])).status,
            Status::NoSignal
        );
    }
    for text in ["кот", "«кот»", "книга — кот!", "книга\nкот"] {
        assert_eq!(ids(&assess(&rules, o, p, a, facts(o, text, &[]))), vec![1]);
    }
    Ok(())
}

#[test]
fn word_exception_covers_only_the_matching_occurrence() -> Result<(), ConfigError> {
    let (o, p, a, c) = fixture();
    let rules = Rules::compile(
        c,
        1,
        &[
            rule(
                1,
                Pattern::Word {
                    text: "spam",
                    mode: WordMode::WholeWord,
                },
            ),
            except(
                2,
                1,
                Pattern::Word {
                    text: "report spam",
                    mode: WordMode::WholeWord,
                },
            ),
        ],
    )?;
    assert_eq!(
        assess(&rules, o, p, a, facts(o, "report spam", &[])).status,
        Status::NoSignal
    );
    assert_eq!(
        ids(&assess(&rules, o, p, a, facts(o, "report spam; spam", &[]))),
        vec![1]
    );
    Ok(())
}

#[test]
fn overlapping_literal_occurrences_cannot_be_hidden_by_one_exception() -> Result<(), ConfigError> {
    let (o, p, a, c) = fixture();
    let rules = Rules::compile(
        c,
        1,
        &[
            rule(
                1,
                Pattern::Word {
                    text: "aaa",
                    mode: WordMode::Literal,
                },
            ),
            except(
                2,
                1,
                Pattern::Word {
                    text: "baaa",
                    mode: WordMode::Literal,
                },
            ),
        ],
    )?;
    assert_eq!(
        assess(&rules, o, p, a, facts(o, "baaa", &[])).status,
        Status::NoSignal
    );
    assert_eq!(
        ids(&assess(&rules, o, p, a, facts(o, "baaaa", &[]))),
        vec![1]
    );
    Ok(())
}

#[test]
fn folded_word_and_quote_are_review_only() -> Result<(), ConfigError> {
    let (o, p, a, c) = fixture();
    let rules = Rules::compile(
        c,
        1,
        &[rule(
            1,
            Pattern::Word {
                text: "слово",
                mode: WordMode::FoldedWord,
            },
        )],
    )?;
    let result = assess(&rules, o, p, a, facts(o, "СЛОВО", &[]));
    assert_eq!(result.signals[0].finding.evidence, Evidence::Heuristic);
    let rules = Rules::compile(
        c,
        1,
        &[rule(
            1,
            Pattern::Word {
                text: "слово",
                mode: WordMode::WholeWord,
            },
        )],
    )?;
    let f = Facts {
        original: false,
        ..facts(o, "слово", &[])
    };
    let result = assess(&rules, o, p, a, f);
    assert_eq!(
        decide(o, p, a, &result.signals).disposition,
        Disposition::Review
    );
    Ok(())
}

#[test]
fn captions_edits_and_replay_use_exact_revision() -> Result<(), ConfigError> {
    let (mut o, p, mut a, c) = fixture();
    let rules = Rules::compile(c, 1, &[rule(1, Pattern::Host("deny.example"))])?;
    o.kind = MessageKind::Caption;
    let entity = Entity {
        offset: 0,
        length: 4,
        kind: EntityKind::TextLink("https://deny.example"),
    };
    let entities = [entity];
    let stale = facts(o, "book", &entities);
    let first = assess(&rules, o, p, a, stale);
    assert_eq!(ids(&first), vec![1]);
    o.kind = MessageKind::EditedCaption;
    o.key.revision += 1;
    a.observation = o.key;
    assert_eq!(assess(&rules, o, p, a, stale).status, Status::Unavailable);
    let edited = assess(&rules, o, p, a, facts(o, "book", &[]));
    assert_eq!(edited.status, Status::NoSignal);
    let first_edit = assess(&rules, o, p, a, facts(o, "book", &entities));
    let decision = decide(o, p, a, &first_edit.signals);
    o.key.update_id += 1;
    a.observation = o.key;
    let replay = assess(&rules, o, p, a, facts(o, "book", &entities));
    assert_eq!(decision, decide(o, p, a, &replay.signals));
    Ok(())
}

#[test]
fn rights_modes_and_exemptions_are_independent() -> Result<(), ConfigError> {
    let (o, mut p, mut a, c) = fixture();
    let rules = Rules::compile(
        c,
        1,
        &[rule(
            1,
            Pattern::Word {
                text: "word",
                mode: WordMode::Literal,
            },
        )],
    )?;
    let mut f = facts(o, "word", &[]);
    p.modes.link_word = Mode::Off;
    assert_eq!(assess(&rules, o, p, a, f).status, Status::Disabled);
    p.modes.link_word = Mode::Observe;
    let result = assess(&rules, o, p, a, f);
    assert_eq!(
        decide(o, p, a, &result.signals).disposition,
        Disposition::Observe
    );
    p.modes.link_word = Mode::Automatic;
    a.within_delete_window = false;
    let result = assess(&rules, o, p, a, f);
    assert_eq!(
        decide(o, p, a, &result.signals).disposition,
        Disposition::Review
    );
    f.list = ListResult::Exempt;
    assert_eq!(assess(&rules, o, p, a, f).status, Status::Exempt);
    f.list = ListResult::Conflict;
    assert_eq!(assess(&rules, o, p, a, f).status, Status::Unavailable);
    Ok(())
}

#[test]
fn foreign_policy_partial_coverage_and_unknown_actor_are_unavailable() -> Result<(), ConfigError> {
    let (mut o, p, mut a, c) = fixture();
    let rules = Rules::compile(c, 1, &[])?;
    let f = facts(o, "book", &[]);
    let other = Rules::compile(Community { chat_id: -101, ..c }, 1, &[])?;
    assert_eq!(assess(&other, o, p, a, f).status, Status::Unavailable);
    o.coverage = Coverage::Partial;
    assert_eq!(assess(&rules, o, p, a, f).status, Status::Unavailable);
    o.coverage = Coverage::Complete;
    a.actor_status = ActorStatus::Uncertain;
    assert_eq!(assess(&rules, o, p, a, f).status, Status::Unavailable);
    Ok(())
}

#[test]
fn update_requires_current_configuration_grant_and_new_revision() {
    let (_, _, _, c) = fixture();
    let current = Current {
        community: c,
        policy_revision: 1,
        grant_revision: 2,
        now: 100,
        connected: true,
        enabled: true,
    };
    let request = AccessRequest {
        community: c,
        actor: Subject::User(42),
        policy_revision: 1,
        grant_revision: 2,
        capability: Capability::Configure,
    };
    let mut grant = Grant {
        community: c,
        actor: request.actor,
        policy_revision: 1,
        grant_revision: 2,
        observed_at: 99,
        valid_until: 101,
        role: Role::Owner,
        capabilities: &[Capability::Configure],
        telegram_status: TelegramStatus::Administrator,
        rights: Rights::default(),
    };
    assert!(Rules::prepare_update(request, grant, current, 2, &[]).is_ok());
    assert!(matches!(
        Rules::prepare_update(request, grant, current, 1, &[]),
        Err(ConfigError::Scope)
    ));
    grant.role = Role::ReadOnly;
    assert!(matches!(
        Rules::prepare_update(request, grant, current, 2, &[]),
        Err(ConfigError::Access(_))
    ));
    grant.role = Role::Owner;
    grant.valid_until = 100;
    assert!(matches!(
        Rules::prepare_update(request, grant, current, 2, &[]),
        Err(ConfigError::Access(_))
    ));
}

#[test]
fn malformed_patterns_duplicate_ids_and_resource_limits_are_rejected() -> Result<(), ConfigError> {
    let (o, p, a, c) = fixture();
    let r = rule(1, Pattern::Host("book.example"));
    assert!(matches!(
        Rules::compile(c, 1, &vec![r; MAX_RULES + 1]),
        Err(ConfigError::Capacity)
    ));
    assert!(matches!(
        Rules::compile(c, 1, &[r, r]),
        Err(ConfigError::DuplicateId)
    ));
    for pattern in [
        Pattern::Host("*.book.example"),
        Pattern::Host("книга.example"),
        Pattern::Url("https://book.example/%"),
        Pattern::Word {
            text: "",
            mode: WordMode::Literal,
        },
    ] {
        assert!(matches!(
            Rules::compile(c, 1, &[rule(1, pattern)]),
            Err(ConfigError::InvalidRule)
        ));
    }
    let rules = Rules::compile(
        c,
        1,
        &[rule(
            1,
            Pattern::Word {
                text: "a",
                mode: WordMode::Literal,
            },
        )],
    )?;
    let text = "a".repeat(MAX_MATCHES + 1);
    let result = assess(&rules, o, p, a, facts(o, &text, &[]));
    assert_eq!(result.status, Status::Partial);
    assert!(result.signals.is_empty());
    let text = "a".repeat(MAX_TEXT_BYTES + 1);
    assert_eq!(
        assess(&rules, o, p, a, facts(o, &text, &[])).status,
        Status::Unavailable
    );
    Ok(())
}

#[test]
fn exception_does_not_disable_spam_or_flood() -> Result<(), ConfigError> {
    let (o, mut p, a, c) = fixture();
    let rules = Rules::compile(
        c,
        1,
        &[
            rule(1, Pattern::Domain("book.example")),
            except(2, 1, Pattern::Host("book.example")),
        ],
    )?;
    let entities = [Entity {
        offset: 0,
        length: 4,
        kind: EntityKind::TextLink("https://book.example"),
    }];
    let result = assess(&rules, o, p, a, facts(o, "book", &entities));
    assert_eq!(result.status, Status::NoSignal);
    p.modes.flood = Mode::Review;
    let flood = Signal {
        observation: o.key,
        policy_revision: 1,
        finding: Finding {
            reason: Reason::RateExceeded,
            evidence: Evidence::Heuristic,
        },
    };
    let mut signals = result.signals;
    signals.push(flood);
    assert_eq!(decide(o, p, a, &signals).disposition, Disposition::Review);
    Ok(())
}
