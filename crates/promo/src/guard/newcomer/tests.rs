use super::*;
use crate::guard::captcha;
use crate::guard::policy::{Community, ListResult, MemberState};
use crate::guard::{
    decide, filters, ActorStatus, AuthoritySnapshot, Coverage, Disposition, Evidence, MessageKey,
    MessageKind, Mode, Modes, Observation, ObservationKey, Policy, Sender,
};
use panda_core::{Environment, Profile, Scope};

fn fixture() -> (Config, Context) {
    let community = Community {
        scope: Scope {
            profile: Profile::Promo,
            environment: Environment::Test,
        },
        chat_id: -100,
    };
    let config = Config {
        community,
        revision: 1,
        options: Options {
            first_message: Some(60),
            links: Some(LinkWindow {
                seconds: 120,
                rule_id: 17,
            }),
            media: Some(180),
        },
    };
    let permissions = Snapshot {
        defaults: Permissions::ALL,
        individual: None,
        effective: Permissions::ALL,
    };
    let context = Context {
        live: Live {
            key: Key {
                community,
                user: 42,
                episode: 7,
            },
            policy_revision: 1,
            now: 100,
            observed_at: 99,
            valid_until: 1000,
            connected: true,
            enabled: true,
            verified: true,
            continuous: true,
            supergroup: true,
            can_restrict: true,
            membership: MemberState::Regular,
            permissions,
            owned_version: None,
            external_conflict: false,
        },
        admitted_at: Some(90),
        writable_since: Some(100),
        observed_through: 100,
    };
    (config, context)
}

fn at(mut context: Context, now: u64) -> Context {
    context.live.now = now;
    context.observed_through = now;
    context
}

fn publication(context: Context, time: u64, kind: MessageKind) -> Publication {
    Publication {
        episode: context.live.key,
        observation: Observation {
            key: ObservationKey {
                message: MessageKey {
                    scope: context.live.key.community.scope,
                    chat_id: context.live.key.community.chat_id,
                    message_id: 5,
                },
                update_id: 9,
                revision: 1,
            },
            sender: Sender::User(context.live.key.user),
            kind,
            coverage: Coverage::Complete,
        },
        at: time,
    }
}

fn policy(context: Context) -> Policy {
    Policy {
        scope: context.live.key.community.scope,
        chat_id: context.live.key.community.chat_id,
        revision: context.live.policy_revision,
        enabled: true,
        modes: Modes {
            link_word: Mode::Automatic,
            ..Modes::default()
        },
    }
}

fn authority(event: Publication) -> AuthoritySnapshot {
    AuthoritySnapshot {
        observation: event.observation.key,
        policy_revision: 1,
        community_verified: true,
        actor_status: ActorStatus::VerifiedRegularUser,
        can_delete: true,
        within_delete_window: true,
    }
}

fn facts<'a>(
    event: Publication,
    text: &'a str,
    entities: &'a [filters::Entity<'a>],
) -> filters::Facts<'a> {
    filters::Facts {
        observation: event.observation.key,
        policy_revision: 1,
        text,
        entities,
        list: ListResult::NoMatch,
        complete: true,
        original: true,
    }
}

#[test]
fn silent_reader_with_default_options_is_never_a_violation() -> Result<(), Problem> {
    let (mut c, context) = fixture();
    c.options = Options::default();
    let s = State::begin(c, context)?;
    assert_eq!(s.first(), First::Off);
    assert_eq!(s.tick(at(context, 900))?, s);
    assert_eq!(s.media(context, 1), Err(Problem::Config));
    Ok(())
}

#[test]
fn start_requires_confirmed_membership_and_actual_writable_time() -> Result<(), Problem> {
    let (c, mut context) = fixture();
    assert_eq!(
        State::begin(
            c,
            Context {
                admitted_at: None,
                ..context
            }
        ),
        Err(Problem::Authority)
    );
    assert_eq!(
        State::begin(
            c,
            Context {
                writable_since: None,
                ..context
            }
        ),
        Err(Problem::Authority)
    );
    context.live.permissions.defaults = Permissions::NONE;
    context.live.permissions.effective = Permissions::NONE;
    assert_eq!(State::begin(c, context), Err(Problem::Authority));
    let (_, context) = fixture();
    let s = State::begin(c, context)?;
    assert_eq!(s.started(), 100);
    assert_eq!(s.first(), First::Awaiting { until: 160 });
    assert_eq!(
        s.observe(context, publication(context, 99, MessageKind::Text))?,
        s
    );
    Ok(())
}

#[test]
fn first_message_counts_publication_not_edits_bots_or_service() -> Result<(), Problem> {
    let (c, context) = fixture();
    let s = State::begin(c, context)?;
    let later = at(context, 120);
    for kind in [
        MessageKind::EditedText,
        MessageKind::EditedCaption,
        MessageKind::Service,
        MessageKind::Unsupported,
    ] {
        assert_eq!(s.observe(later, publication(later, 110, kind))?, s);
    }
    for sender in [
        Sender::Bot(42),
        Sender::Chat(-42),
        Sender::Unknown,
        Sender::User(43),
    ] {
        let mut event = publication(later, 110, MessageKind::Text);
        event.observation.sender = sender;
        assert_eq!(s.observe(later, event)?, s);
    }
    for kind in [
        MessageKind::Text,
        MessageKind::Caption,
        MessageKind::Forwarded,
        MessageKind::Album,
    ] {
        let event = publication(later, 110, kind);
        let done = s.observe(later, event)?;
        assert_eq!(done.first(), First::Satisfied { message: 5 });
        assert_eq!(done.version(), s.version() + 1);
        assert_eq!(done.observe(later, event)?, done);
    }
    Ok(())
}

#[test]
fn event_time_and_complete_watermark_control_absence_review() -> Result<(), Problem> {
    let (c, context) = fixture();
    let s = State::begin(c, context)?;
    let mut later = at(context, 170);
    later.observed_through = 159;
    assert_eq!(s.tick(later)?, s);
    later.observed_through = 160;
    let review = s.tick(later)?;
    assert_eq!(review.first(), First::ReviewNoMessage { until: 160 });
    assert_eq!(
        review.observe(later, publication(later, 160, MessageKind::Text))?,
        review
    );
    let corrected = review.observe(later, publication(later, 159, MessageKind::Text))?;
    assert_eq!(corrected.first(), First::Satisfied { message: 5 });
    assert_eq!(
        s.observe(later, publication(later, 159, MessageKind::Text))?
            .version(),
        s.version() + 1
    );
    Ok(())
}

#[test]
fn gaps_external_mute_disable_and_new_policy_do_not_punish() -> Result<(), Problem> {
    let (c, context) = fixture();
    let s = State::begin(c, context)?;
    let later = at(context, 170);
    let mut gap = later;
    gap.live.continuous = false;
    assert_eq!(s.tick(gap)?.first(), First::Manual);
    let interrupted = Context {
        writable_since: Some(150),
        ..later
    };
    assert_eq!(s.tick(interrupted)?.first(), First::Manual);
    let mut disabled = later;
    disabled.live.enabled = false;
    let closed = s.tick(disabled)?;
    assert!(closed.closed());
    assert_eq!(closed.first(), First::Manual);
    assert_eq!(closed.tick(later)?, closed);
    let mut changed = later;
    changed.live.policy_revision = 2;
    assert!(s.tick(changed)?.closed());
    let mut other = later;
    other.live.key.episode += 1;
    assert_eq!(s.tick(other), Err(Problem::Scope));
    let mut event = publication(later, 110, MessageKind::Text);
    event.observation.coverage = Coverage::Partial;
    assert_eq!(s.observe(later, event)?.first(), First::Manual);
    Ok(())
}

#[test]
fn contextual_link_filter_checks_hidden_target_and_expires() -> Result<(), Problem> {
    let (mut c, context) = fixture();
    c.options.first_message = None;
    let s = State::begin(c, context)?;
    let later = at(context, 120);
    let event = publication(later, 120, MessageKind::Text);
    let entities = [filters::Entity {
        offset: 3,
        length: 4,
        kind: filters::EntityKind::TextLink("https://book.example"),
    }];
    let p = policy(later);
    let a = authority(event);
    let f = facts(event, "📚 book", &entities);
    let LinkOutcome::Signal(signal) = s.links(later, event, p, a, f) else {
        return Err(Problem::Conflict);
    };
    assert_eq!(signal.finding.evidence, Evidence::ExplicitRule(17));
    assert_eq!(
        decide(event.observation, p, a, &[signal]).disposition,
        Disposition::DeleteCandidate
    );
    assert_eq!(
        s.links(later, event, p, a, facts(event, "book", &[])),
        LinkOutcome::NoSignal
    );
    assert_eq!(s.links(at(context, 220), event, p, a, f), LinkOutcome::Off);
    let malformed = [filters::Entity {
        offset: 1,
        length: 1,
        kind: filters::EntityKind::Url,
    }];
    assert_eq!(
        s.links(later, event, p, a, facts(event, "📚 book", &malformed)),
        LinkOutcome::Unavailable
    );
    let unsupported = [filters::Entity {
        offset: 3,
        length: 4,
        kind: filters::EntityKind::TextLink("https://книга.example"),
    }];
    assert_eq!(
        s.links(later, event, p, a, facts(event, "📚 book", &unsupported)),
        LinkOutcome::Unavailable
    );
    Ok(())
}

#[test]
fn link_exemptions_quote_mode_and_revision_are_independent() -> Result<(), Problem> {
    let (c, context) = fixture();
    let s = State::begin(c, context)?;
    let event = publication(context, 100, MessageKind::Text);
    let entities = [filters::Entity {
        offset: 0,
        length: 4,
        kind: filters::EntityKind::TextLink("https://book.example"),
    }];
    let f = facts(event, "book", &entities);
    let mut p = policy(context);
    let a = authority(event);
    let exempt = filters::Facts {
        list: ListResult::Exempt,
        ..f
    };
    assert_eq!(s.links(context, event, p, a, exempt), LinkOutcome::Exempt);
    let quote = filters::Facts {
        original: false,
        ..f
    };
    let LinkOutcome::Signal(signal) = s.links(context, event, p, a, quote) else {
        return Err(Problem::Conflict);
    };
    assert_eq!(signal.finding.evidence, Evidence::Heuristic);
    assert_eq!(
        decide(event.observation, p, a, &[signal]).disposition,
        Disposition::Review
    );
    p.modes.link_word = Mode::Off;
    assert_eq!(s.links(context, event, p, a, f), LinkOutcome::Off);
    p.revision = 2;
    assert_eq!(s.links(context, event, p, a, f), LinkOutcome::Unavailable);
    Ok(())
}

fn captcha_lease(id: u64, until: u64) -> Lease {
    Lease {
        id,
        purpose: Purpose::Captcha,
        allowed: Permissions::ALL.without(Permissions::CONTENT),
        expiry: Expiry::Until(until),
    }
}

fn media_lease(id: u64, until: u64) -> Lease {
    Lease {
        id,
        purpose: Purpose::NewcomerMedia,
        allowed: Permissions::ALL.without(Permissions::MEDIA),
        expiry: Expiry::Until(until),
    }
}

fn snapshot(baseline: Snapshot, allowed: Permissions, expiry: Expiry) -> Snapshot {
    let effective = baseline.effective.intersect(allowed);
    Snapshot {
        defaults: baseline.defaults,
        individual: Some(Individual {
            allowed: effective,
            expiry,
        }),
        effective,
    }
}

fn owned(mut live: Live, current: Snapshot, version: u64) -> Live {
    live.permissions = current;
    live.membership = MemberState::Restricted;
    live.owned_version = Some(version);
    live
}

#[test]
fn media_plan_changes_only_media_and_never_extends_past_window() -> Result<(), Problem> {
    let (c, context) = fixture();
    let s = State::begin(c, context)?;
    let plan = s.media(context, 1)?;
    assert_eq!(plan.expected_version, None);
    assert_eq!(plan.next_reconcile, Some(280));
    assert_eq!(
        plan.desired.effective,
        Permissions::ALL.without(Permissions::MEDIA)
    );
    assert!(plan.desired.effective.contains(Permissions::SEND_MESSAGES));
    assert_eq!(s.media(at(context, 250), 2), Err(Problem::UnsafeDuration));
    let restricted = owned(context.live, plan.desired, 1);
    assert_eq!(
        initial(restricted, media_lease(2, 300)),
        Err(Problem::Authority)
    );
    Ok(())
}

#[test]
fn initial_rejects_unsafe_duration_wrong_purpose_and_missing_rights() {
    let (_, context) = fixture();
    let l = context.live;
    for until in [99, 100, 130, 100 + MAX_WINDOW + 1] {
        assert_eq!(
            initial(l, captcha_lease(1, until)),
            Err(Problem::UnsafeDuration)
        );
    }
    let mut lease = media_lease(1, 200);
    lease.allowed = Permissions::NONE;
    assert_eq!(initial(l, lease), Err(Problem::Config));
    for live in [
        Live {
            supergroup: false,
            ..l
        },
        Live {
            can_restrict: false,
            ..l
        },
        Live {
            enabled: false,
            ..l
        },
        Live {
            membership: MemberState::Administrator,
            ..l
        },
        Live {
            external_conflict: true,
            ..l
        },
    ] {
        assert_eq!(
            initial(live, captcha_lease(1, 200)),
            Err(Problem::Authority)
        );
    }
}

#[test]
fn expired_owned_restriction_restores_exact_baseline_or_noops_after_native_expiry(
) -> Result<(), Problem> {
    let (_, context) = fixture();
    let mut l = context.live;
    let defaults = Permissions::ALL.without(Permissions::from_bits(0x0400).ok_or(Problem::Config)?);
    l.permissions.defaults = defaults;
    l.permissions.effective = defaults;
    let lease = captcha_lease(1, 150);
    let applied = initial(l, lease)?.desired;
    let leases = [lease];
    let ledger = Ledger {
        key: l.key,
        policy_revision: 1,
        version: 3,
        baseline: l.permissions,
        applied,
        leases: &leases,
    };
    l.now = 150;
    let plan = release(owned(l, applied, 3), ledger, 1, Release::Expired)?;
    assert_eq!(plan.mutation, Mutation::ReleaseToBaseline);
    assert_eq!(plan.desired, ledger.baseline);
    assert_eq!(plan.expected_version, Some(3));
    assert_eq!(
        release(l, ledger, 1, Release::Expired)?.mutation,
        Mutation::None
    );
    Ok(())
}

#[test]
fn release_preserves_other_active_moderation_and_deadline() -> Result<(), Problem> {
    let (_, context) = fixture();
    let l = context.live;
    let first = captcha_lease(1, 150);
    let other = Lease {
        id: 2,
        purpose: Purpose::Moderation,
        allowed: Permissions::ALL.without(Permissions::SEND_MESSAGES),
        expiry: Expiry::Until(250),
    };
    let leases = [first, other];
    let applied = snapshot(
        l.permissions,
        first.allowed.intersect(other.allowed),
        other.expiry,
    );
    let ledger = Ledger {
        key: l.key,
        policy_revision: 1,
        version: 4,
        baseline: l.permissions,
        applied,
        leases: &leases,
    };
    let now = owned(Live { now: 160, ..l }, applied, 4);
    let plan = release(now, ledger, 1, Release::Expired)?;
    assert_eq!(plan.desired.effective, other.allowed);
    assert_eq!(plan.next_reconcile, Some(250));
    assert_eq!(
        plan.mutation,
        Mutation::Apply(Individual {
            allowed: other.allowed,
            expiry: other.expiry
        })
    );
    assert_eq!(
        release(now, ledger, 2, Release::Expired),
        Err(Problem::Authority)
    );
    Ok(())
}

#[test]
fn remaining_short_or_indefinite_sanction_is_never_rewritten_as_permanent() {
    let (_, context) = fixture();
    let l = context.live;
    let first = captcha_lease(1, 150);
    for expiry in [Expiry::Until(180), Expiry::Indefinite] {
        let other = Lease {
            id: 2,
            purpose: Purpose::Moderation,
            allowed: Permissions::ALL.without(Permissions::SEND_MESSAGES),
            expiry,
        };
        let leases = [first, other];
        let applied = snapshot(
            l.permissions,
            first.allowed.intersect(other.allowed),
            expiry,
        );
        let ledger = Ledger {
            key: l.key,
            policy_revision: 1,
            version: 4,
            baseline: l.permissions,
            applied,
            leases: &leases,
        };
        let now = owned(Live { now: 150, ..l }, applied, 4);
        assert_eq!(
            release(now, ledger, 1, Release::Expired),
            Err(Problem::UnsafeDuration)
        );
    }
}

#[test]
fn disabled_cleanup_removes_only_owned_lease_and_conflicts_are_manual() -> Result<(), Problem> {
    let (_, context) = fixture();
    let l = context.live;
    let lease = media_lease(1, 200);
    let applied = initial(l, lease)?.desired;
    let leases = [lease];
    let ledger = Ledger {
        key: l.key,
        policy_revision: 1,
        version: 1,
        baseline: l.permissions,
        applied,
        leases: &leases,
    };
    let mut now = owned(
        Live {
            enabled: false,
            ..l
        },
        applied,
        1,
    );
    assert_eq!(
        release(now, ledger, 1, Release::Disabled)?.mutation,
        Mutation::ReleaseToBaseline
    );
    now.owned_version = Some(2);
    assert_eq!(
        release(now, ledger, 1, Release::Disabled),
        Err(Problem::Conflict)
    );
    now.owned_version = Some(1);
    now.external_conflict = true;
    assert_eq!(
        release(now, ledger, 1, Release::Disabled),
        Err(Problem::Authority)
    );
    now.external_conflict = false;
    now.permissions = snapshot(l.permissions, Permissions::NONE, Expiry::Until(200));
    assert_eq!(
        release(now, ledger, 1, Release::Disabled),
        Err(Problem::Conflict)
    );
    now.permissions = applied;
    now.permissions.defaults = Permissions::NONE;
    now.permissions.effective = Permissions::NONE;
    assert_eq!(
        release(now, ledger, 1, Release::Disabled),
        Err(Problem::Conflict)
    );
    now.permissions = applied;
    now.key.episode += 1;
    assert_eq!(
        release(now, ledger, 1, Release::Disabled),
        Err(Problem::Scope)
    );
    Ok(())
}

struct Correct;
impl captcha::Verify for Correct {
    fn check(&self, _: captcha::Key, _: captcha::Round, _: u8) -> captcha::Verdict {
        captcha::Verdict::Correct
    }
}

#[test]
fn captcha_release_requires_exact_verified_episode_and_owned_lease() -> Result<(), Problem> {
    let (_, context) = fixture();
    let l = context.live;
    let lease = captcha_lease(1, 200);
    let applied = initial(l, lease)?.desired;
    let leases = [lease];
    let ledger = Ledger {
        key: l.key,
        policy_revision: 1,
        version: 1,
        baseline: l.permissions,
        applied,
        leases: &leases,
    };
    let live = captcha::Live {
        key: captcha::Key {
            community: l.key.community,
            user: l.key.user,
            episode: l.key.episode,
            flow: captcha::Flow::Member,
        },
        policy_revision: 1,
        now: 100,
        episode_started: 90,
        observed_at: 99,
        valid_until: 300,
        connected: true,
        enabled: true,
        verified: true,
        continuous: true,
        captcha_list: ListResult::NoMatch,
        admission_list: ListResult::NoMatch,
        supergroup: true,
        can_invite: true,
        can_restrict: true,
        membership: captcha::Membership::RestrictedOwned(1),
        contact: captcha::Contact::Group {
            chat: l.key.community.chat_id,
        },
        guard_conflict: false,
    };
    let round = captcha::Round {
        handle: captcha::Handle([1; 16]),
        choices: 1,
    };
    let config = captcha::Config {
        revision: 1,
        kind: captcha::Kind::Button,
        attempts: 1,
        timeout: 100,
    };
    let s = captcha::Session::create(config, live, round)
        .map_err(|_| Problem::Authority)?
        .delivery(
            live,
            round.handle,
            captcha::Delivery::Confirmed { message: 9 },
        )
        .map_err(|_| Problem::Authority)?;
    let now = owned(l, applied, 1);
    assert_eq!(
        release(now, ledger, 1, Release::PassedCaptcha(&s)),
        Err(Problem::Authority)
    );
    let passed = s
        .answer(
            live,
            captcha::Callback {
                key: live.key,
                actor: l.key.user,
                inbox_id: 1,
                message: 9,
                contact: live.contact,
                handle: round.handle,
                choice: 0,
            },
            &Correct,
        )
        .map_err(|_| Problem::Authority)?;
    assert_eq!(
        release(now, ledger, 1, Release::PassedCaptcha(&passed))?.mutation,
        Mutation::ReleaseToBaseline
    );
    assert_eq!(
        release(
            Live { now: 131, ..now },
            ledger,
            1,
            Release::PassedCaptcha(&passed)
        ),
        Err(Problem::Authority)
    );
    Ok(())
}

#[test]
fn conflicting_ledger_and_other_expired_rows_do_not_release() {
    let (_, context) = fixture();
    let l = context.live;
    let lease = captcha_lease(1, 150);
    let applied = snapshot(l.permissions, lease.allowed, lease.expiry);
    let duplicate = [lease, lease];
    let now = owned(Live { now: 150, ..l }, applied, 1);
    let ledger = Ledger {
        key: l.key,
        policy_revision: 1,
        version: 1,
        baseline: l.permissions,
        applied,
        leases: &duplicate,
    };
    assert_eq!(
        release(now, ledger, 1, Release::Expired),
        Err(Problem::Conflict)
    );
    let other = media_lease(2, 150);
    let leases = [lease, other];
    assert_eq!(
        release(
            now,
            Ledger {
                leases: &leases,
                ..ledger
            },
            1,
            Release::Expired
        ),
        Err(Problem::Manual)
    );
}
