use super::*;
use crate::guard::flood::{Category, Counts, Outcome};
use crate::guard::{MessageKey, Modes};
use panda_core::{Environment, Profile, Scope};

fn fixture() -> (Observation, Policy, AuthoritySnapshot, Settings) {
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
            flood: Mode::Review,
            scam: Mode::Review,
            repetition: Mode::Review,
            link_word: Mode::Automatic,
            raid: Mode::Review,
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
    let settings = Settings {
        community: Community {
            scope,
            chat_id: -100,
        },
        policy_revision: 1,
        min_families: 2,
        link_threshold: Some(3),
        word_splitter: true,
    };
    (observation, policy, authority, settings)
}

fn compile(settings: Settings) -> Result<Rules, ConfigError> {
    Rules::compile(
        settings,
        &[
            Phrase {
                id: 2,
                text: "remote work",
            },
            Phrase {
                id: 1,
                text: "пишите в личку",
            },
        ],
    )
}

fn facts(observation: Observation, text: &str, links: usize) -> Facts<'_> {
    Facts {
        observation: observation.key,
        policy_revision: 1,
        text,
        link_entities: links,
        origin: Origin::Original,
        list: ListResult::NoMatch,
        approved_publication: false,
        complete: true,
    }
}

fn feed(signals: &[Signal]) -> Feed<'_> {
    Feed {
        signals,
        complete: true,
    }
}

fn signal(o: Observation, reason: Reason, evidence: Evidence) -> Signal {
    Signal {
        observation: o.key,
        policy_revision: 1,
        finding: Finding { reason, evidence },
    }
}

#[test]
fn normal_multilingual_book_messages_are_not_spam() -> Result<(), ConfigError> {
    let (o, p, a, settings) = fixture();
    let rules = compile(settings)?;
    let normal = [
        ("Когда выйдет новая глава? t.me/bookclub", 1),
        ("New translation: chapter 15 is available.", 1),
        ("新章节已经更新，感谢译者！", 0),
        ("کتاب تازه منتشر شد", 0),
        ("I work remotely and read novels.", 0),
        ("Подборка трёх книг, три ссылки на источники", 3),
        ("Пишите в личку, если заметили опечатку", 0),
        ("The heroine discusses remote work.", 0),
        ("👩‍💻 хороший перевод", 0),
    ];
    for (text, links) in normal {
        let result = assess(&rules, o, p, a, facts(o, text, links), feed(&[]));
        assert_eq!(result.status, Status::NoCombination);
        assert_eq!(result.decision.disposition, Disposition::NoSignal);
    }
    Ok(())
}

#[test]
fn combination_is_review_only_and_evidence_has_no_raw_text() -> Result<(), ConfigError> {
    let (o, p, a, settings) = fixture();
    let rules = compile(settings)?;
    let result = assess(
        &rules,
        o,
        p,
        a,
        facts(o, "Remote work! ПИШИТЕ В ЛИЧКУ", 3),
        feed(&[]),
    );
    assert_eq!(result.status, Status::Suspicious);
    assert_eq!(result.phrase_ids, vec![1, 2]);
    assert_eq!(
        result.indicators,
        vec![Indicator::SolicitationPhrase, Indicator::LinkDensity]
    );
    assert_eq!(result.decision.disposition, Disposition::Review);
    assert_eq!(
        result.decision.findings,
        vec![Finding {
            reason: Reason::SpamPattern,
            evidence: Evidence::Heuristic,
        }]
    );
    Ok(())
}

#[test]
fn correlated_indicators_do_not_multiply_evidence() -> Result<(), ConfigError> {
    let (o, p, a, settings) = fixture();
    let rules = compile(settings)?;
    let result = assess(&rules, o, p, a, facts(o, "bo\u{200B}ok", 4), feed(&[]));
    assert_eq!(result.status, Status::NoCombination);
    assert_eq!(result.indicators.len(), 2);
    let s = [
        signal(o, Reason::RateExceeded, Evidence::Heuristic),
        signal(o, Reason::RepeatedContent, Evidence::Heuristic),
        signal(o, Reason::RaidPattern, Evidence::Heuristic),
    ];
    let result = assess(&rules, o, p, a, facts(o, "book", 0), feed(&s));
    assert_eq!(result.status, Status::NoCombination);
    assert_eq!(result.indicators.len(), 3);
    assert_eq!(result.decision.findings.len(), 3);
    Ok(())
}

#[test]
fn disabled_and_observe_only_detectors_do_not_escalate() -> Result<(), ConfigError> {
    let (o, mut p, a, settings) = fixture();
    let rules = compile(settings)?;
    let s = [signal(o, Reason::RateExceeded, Evidence::Heuristic)];
    p.modes.flood = Mode::Off;
    let f = facts(o, "remote work", 0);
    let result = assess(&rules, o, p, a, f, feed(&s));
    assert_eq!(result.status, Status::NoCombination);
    assert_eq!(result.decision.disposition, Disposition::NoSignal);
    p.modes.flood = Mode::Observe;
    let result = assess(&rules, o, p, a, f, feed(&s));
    assert_eq!(result.status, Status::NoCombination);
    assert_eq!(result.decision.disposition, Disposition::Observe);
    p.modes.spam = Mode::Off;
    p.modes.flood = Mode::Review;
    let result = assess(&rules, o, p, a, f, feed(&s));
    assert_eq!(result.status, Status::Disabled);
    assert_eq!(result.decision.disposition, Disposition::Review);
    p.modes.spam = Mode::Observe;
    p.modes.flood = Mode::Off;
    let result = assess(&rules, o, p, a, facts(o, "remote work", 3), feed(&[]));
    assert_eq!(result.status, Status::Suspicious);
    assert_eq!(result.decision.disposition, Disposition::Observe);
    Ok(())
}

#[test]
fn scoped_exemption_does_not_remove_other_detector_findings() -> Result<(), ConfigError> {
    let (o, p, a, settings) = fixture();
    let rules = compile(settings)?;
    let s = [signal(o, Reason::ProhibitedLink, Evidence::ExplicitRule(9))];
    let mut f = facts(o, "remote work", 4);
    f.approved_publication = true;
    let result = assess(&rules, o, p, a, f, feed(&s));
    assert_eq!(result.status, Status::Exempt);
    assert_eq!(result.decision.disposition, Disposition::DeleteCandidate);
    f.approved_publication = false;
    f.list = ListResult::Exempt;
    let result = assess(&rules, o, p, a, f, feed(&s));
    assert_eq!(result.status, Status::Exempt);
    assert_eq!(result.decision.findings.len(), 1);
    Ok(())
}

#[test]
fn failed_detector_and_partial_input_are_not_safe_verdicts() -> Result<(), ConfigError> {
    let (mut o, p, a, settings) = fixture();
    let rules = compile(settings)?;
    let s = [signal(o, Reason::ProhibitedLink, Evidence::ExplicitRule(9))];
    let incomplete = Feed {
        signals: &s,
        complete: false,
    };
    let result = assess(&rules, o, p, a, facts(o, "remote work", 3), incomplete);
    assert_eq!(result.status, Status::Unavailable);
    assert_eq!(result.decision.disposition, Disposition::Review);
    let mut f = facts(o, "normal book discussion", 0);
    f.complete = false;
    let result = assess(&rules, o, p, a, f, feed(&[]));
    assert_eq!(result.status, Status::Unavailable);
    assert_eq!(result.decision.disposition, Disposition::Deferred);
    o.coverage = Coverage::Partial;
    let result = assess(&rules, o, p, a, facts(o, "remote work", 3), feed(&[]));
    assert_eq!(result.status, Status::Unavailable);
    Ok(())
}

#[test]
fn forwarded_quotes_are_not_solicitation_by_the_sender() -> Result<(), ConfigError> {
    let (mut o, p, a, settings) = fixture();
    let rules = compile(settings)?;
    let mut f = facts(o, "remote work", 4);
    f.origin = Origin::QuotedOrForwarded;
    let result = assess(&rules, o, p, a, f, feed(&[]));
    assert_eq!(result.status, Status::NoCombination);
    assert!(result.indicators.is_empty());
    o.kind = MessageKind::Forwarded;
    let result = assess(&rules, o, p, a, facts(o, "remote work", 4), feed(&[]));
    assert_eq!(result.status, Status::NoCombination);
    assert!(result.indicators.is_empty());
    Ok(())
}

#[test]
fn unknown_bot_channel_and_unsupported_sources_are_unavailable() -> Result<(), ConfigError> {
    let (mut o, p, a, settings) = fixture();
    let rules = compile(settings)?;
    for sender in [
        Sender::Unknown,
        Sender::Bot(7),
        Sender::Chat(-42),
        Sender::User(0),
    ] {
        o.sender = sender;
        let result = assess(&rules, o, p, a, facts(o, "remote work", 4), feed(&[]));
        assert_eq!(result.status, Status::Unavailable);
        assert_ne!(result.decision.disposition, Disposition::DeleteCandidate);
    }
    o.sender = Sender::User(42);
    for kind in [MessageKind::Unsupported, MessageKind::Album] {
        o.kind = kind;
        let result = assess(&rules, o, p, a, facts(o, "remote work", 4), feed(&[]));
        assert_eq!(result.status, Status::Unavailable);
    }
    Ok(())
}

#[test]
fn old_revision_and_foreign_settings_cannot_be_aggregated() -> Result<(), ConfigError> {
    let (mut o, p, mut a, mut settings) = fixture();
    let rules = compile(settings)?;
    let old = signal(o, Reason::RateExceeded, Evidence::Heuristic);
    o.kind = MessageKind::EditedCaption;
    o.key.revision += 1;
    a.observation = o.key;
    let f = facts(o, "remote work", 4);
    let result = assess(&rules, o, p, a, f, feed(&[old]));
    assert_eq!(result.status, Status::Unavailable);
    let current = assess(&rules, o, p, a, f, feed(&[]));
    assert_eq!(current.status, Status::Suspicious);
    let mut replay = o;
    replay.key.update_id += 1;
    a.observation = replay.key;
    let repeated = assess(
        &rules,
        replay,
        p,
        a,
        facts(replay, "remote work", 4),
        feed(&[]),
    );
    assert_eq!(current.decision, repeated.decision);
    settings.community.chat_id = -200;
    let other = compile(settings)?;
    let result = assess(
        &other,
        replay,
        p,
        a,
        facts(replay, "remote work", 4),
        feed(&[]),
    );
    assert_eq!(result.status, Status::Unavailable);
    Ok(())
}

#[test]
fn flood_signal_is_merged_into_one_decision() -> Result<(), ConfigError> {
    let (o, p, a, settings) = fixture();
    let rules = compile(settings)?;
    let flood = Outcome::Counted(Counts {
        category: Category::Publication,
        burst: 8,
        sustained: 8,
        burst_exceeded: true,
        sustained_exceeded: false,
    });
    let findings = flood
        .finding()
        .map(|finding| Signal {
            observation: o.key,
            policy_revision: p.revision,
            finding,
        })
        .into_iter()
        .collect::<Vec<_>>();
    assert_eq!(findings.len(), 1);
    let result = assess(&rules, o, p, a, facts(o, "remote work", 0), feed(&findings));
    assert_eq!(result.status, Status::Suspicious);
    assert_eq!(result.decision.disposition, Disposition::Review);
    assert_eq!(result.decision.findings.len(), 2);
    Ok(())
}

#[test]
fn bounded_input_and_signal_overflow_fail_without_automatic_action() -> Result<(), ConfigError> {
    let (o, p, a, settings) = fixture();
    let rules = compile(settings)?;
    let oversized = "a".repeat(MAX_TEXT_BYTES + 1);
    let result = assess(&rules, o, p, a, facts(o, &oversized, 0), feed(&[]));
    assert_eq!(result.status, Status::Unavailable);
    let result = assess(&rules, o, p, a, facts(o, "book", MAX_LINKS + 1), feed(&[]));
    assert_eq!(result.status, Status::Unavailable);
    let s = vec![signal(o, Reason::ProhibitedLink, Evidence::ExplicitRule(9)); MAX_SIGNALS];
    let result = assess(&rules, o, p, a, facts(o, "remote work", 4), feed(&s));
    assert_eq!(result.status, Status::Unavailable);
    assert_eq!(result.decision.disposition, Disposition::Review);
    Ok(())
}

#[test]
fn phrase_rules_require_whole_words_and_valid_unique_ids() -> Result<(), ConfigError> {
    let (o, p, a, settings) = fixture();
    let rules = compile(settings)?;
    let result = assess(&rules, o, p, a, facts(o, "remote worker", 3), feed(&[]));
    assert_eq!(result.status, Status::NoCombination);
    assert!(result.phrase_ids.is_empty());
    let phrases = [
        Phrase {
            id: 1,
            text: "remote work",
        },
        Phrase {
            id: 2,
            text: "REMOTE WORK!",
        },
    ];
    assert!(matches!(
        Rules::compile(settings, &phrases),
        Err(ConfigError::DuplicatePhrase)
    ));
    assert!(matches!(
        Rules::compile(
            settings,
            &[Phrase {
                id: 1,
                text: "work"
            }]
        ),
        Err(ConfigError::InvalidPhrase)
    ));
    let mut invalid = settings;
    invalid.min_families = 1;
    assert!(matches!(
        Rules::compile(invalid, &[]),
        Err(ConfigError::Limits)
    ));
    Ok(())
}

#[test]
fn copied_splitter_is_narrow_and_never_enough_by_itself() -> Result<(), ConfigError> {
    let (o, p, a, settings) = fixture();
    let rules = compile(settings)?;
    for text in ["bo\u{200B}ok", "ак\u{2060}ция", "ab\u{FEFF}cd"] {
        let result = assess(&rules, o, p, a, facts(o, text, 0), feed(&[]));
        assert_eq!(result.indicators, vec![Indicator::HiddenWordSplitter]);
        assert_eq!(result.status, Status::NoCombination);
    }
    for text in [
        "ab\u{200D}cd",
        "ab\u{200C}cd",
        "אב\u{200F}cd",
        "\u{200B} book",
    ] {
        let result = assess(&rules, o, p, a, facts(o, text, 0), feed(&[]));
        assert!(result.indicators.is_empty());
    }
    Ok(())
}

#[test]
fn list_conflicts_and_revoked_permissions_never_create_delete_candidate() -> Result<(), ConfigError>
{
    let (o, p, mut a, settings) = fixture();
    let rules = compile(settings)?;
    let s = [signal(o, Reason::ProhibitedLink, Evidence::ExplicitRule(9))];
    let mut f = facts(o, "remote work", 3);
    f.list = ListResult::Conflict;
    let result = assess(&rules, o, p, a, f, feed(&s));
    assert_eq!(result.status, Status::Unavailable);
    assert_eq!(result.decision.disposition, Disposition::Review);
    f.list = ListResult::NoMatch;
    a.can_delete = false;
    let result = assess(&rules, o, p, a, f, feed(&s));
    assert_eq!(result.status, Status::Suspicious);
    assert_eq!(result.decision.disposition, Disposition::Review);
    Ok(())
}
