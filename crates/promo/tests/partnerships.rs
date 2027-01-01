use panda_promo::{
    attribution::PublicUsername,
    audience::Period,
    community::{ChatKind, Scope},
    community_settings::{Selection, Settings, Snapshot},
    conversion_report::Coverage,
    directory::{Entry, Proof, Row, Taxonomy},
    overlap::{self, ResultView},
    partnerships::{
        authorize_pair, decide, discover, propose, Candidate, Comparison, Current, Decision,
        Denial, Discovery, DiscoveryKey, Manager, Offer, PairProof, Party, Purpose, Status,
    },
};

const NOW: u64 = 20;

fn party(id: u64) -> Party {
    Party {
        id,
        scope: Scope {
            environment: 1,
            bot_id: 7,
            chat_id: -(id as i64) - 100,
        },
        controller: 12 + id as i64,
        revision: 3,
    }
}

fn current(party: Party) -> Current {
    Current {
        party,
        current_registry: true,
        partnerships_enabled: true,
        receive_offers: true,
        observed_at: 15,
        valid_until: 25,
    }
}

fn manager(party: Party) -> Manager {
    Manager {
        party,
        actor_id: party.controller,
        authorized: true,
        confirmed: true,
        observed_at: 15,
        valid_until: 25,
    }
}

fn offer() -> Offer {
    Offer {
        id: 8,
        revision: 1,
        from: party(1),
        to: party(2),
        purpose: Purpose::Recommendations,
        created_at: 10,
        expires_at: 30,
        status: Status::Proposed,
    }
}

fn pair(offer: Offer) -> PairProof {
    PairProof {
        offer,
        from: current(offer.from),
        to: current(offer.to),
        blocked_either_way: false,
    }
}

fn row<'a>(party: Party, slug: &'a str, name: &'a PublicUsername) -> Row<'a> {
    Row {
        entry: Entry {
            snapshot: Snapshot {
                scope: party.scope,
                controller_id: party.controller,
                revision: party.revision,
                connected: true,
                selection: Selection::Thematic,
                settings: Settings {
                    directory: true,
                    ..Settings::default()
                },
            },
            id: party.id,
            slug,
            metadata_revision: 4,
            title: "Books",
            description: "",
            kind: ChatKind::Supergroup,
            username: name,
            taxonomy: Taxonomy {
                genres: &[2],
                languages: &[1],
                ..Taxonomy::default()
            },
            books: &[],
            cover_id: None,
            members: None,
        },
        proof: Proof {
            scope: party.scope,
            controller_id: party.controller,
            community_revision: party.revision,
            public_id: party.id,
            approved_metadata_revision: 4,
            kind: ChatKind::Supergroup,
            current_registry: true,
            owner_or_manager_current: true,
            bot_rights_current: true,
            directory_approved: true,
            metadata_public: true,
            taxonomy_current: true,
            cover_public: true,
            current_username: name,
            username_scope: party.scope,
            observed_at: 15,
            valid_until: 25,
        },
    }
}

fn name(raw: &str) -> Result<PublicUsername, Denial> {
    PublicUsername::parse(raw).ok_or(Denial::Invalid)
}

fn key() -> DiscoveryKey {
    DiscoveryKey {
        source: party(1),
        period: Period { from: 1, until: 10 },
        definition_revision: 1,
        policy_revision: 2,
        query_id: 3,
    }
}

fn input<'a>(source: &'a Row<'a>, candidates: &'a [Candidate<'a>]) -> Discovery<'a> {
    Discovery {
        key: key(),
        source_row: source,
        current: current(party(1)),
        manager: manager(party(1)),
        complete: true,
        candidates,
    }
}

#[test]
fn offer_requires_distinct_scoped_communities_rate_and_consent() {
    let offer = offer();
    let proof = pair(offer);
    assert_eq!(
        propose(offer, proof, manager(offer.from), true, true, NOW),
        Ok(offer)
    );
    assert_eq!(
        propose(offer, proof, manager(offer.from), false, true, NOW),
        Err(Denial::Duplicate)
    );
    assert_eq!(
        propose(offer, proof, manager(offer.from), true, false, NOW),
        Err(Denial::RateLimited)
    );
    let blocked = PairProof {
        blocked_either_way: true,
        ..proof
    };
    assert_eq!(
        propose(offer, blocked, manager(offer.from), true, true, NOW),
        Err(Denial::Blocked)
    );
    let opted_out = PairProof {
        to: Current {
            receive_offers: false,
            ..proof.to
        },
        ..proof
    };
    assert_eq!(
        propose(offer, opted_out, manager(offer.from), true, true, NOW),
        Err(Denial::Unauthorized)
    );
    assert_eq!(
        propose(offer, proof, manager(offer.to), true, true, NOW),
        Err(Denial::Unauthorized)
    );
    let self_offer = Offer {
        to: offer.from,
        ..offer
    };
    assert_eq!(
        propose(
            self_offer,
            pair(self_offer),
            manager(offer.from),
            true,
            true,
            NOW
        ),
        Err(Denial::Invalid)
    );
}

#[test]
fn acceptance_only_by_recipient_and_exact_revision() -> Result<(), Denial> {
    let offer = offer();
    assert_eq!(
        decide(
            offer,
            offer,
            pair(offer),
            manager(offer.from),
            Decision::Accept,
            NOW
        ),
        Err(Denial::WrongPhase)
    );
    let accepted = decide(
        offer,
        offer,
        pair(offer),
        manager(offer.to),
        Decision::Accept,
        NOW,
    )?;
    assert_eq!(accepted.status, Status::Accepted);
    assert_eq!(accepted.revision, 2);
    assert_eq!(
        authorize_pair(offer, pair(offer), NOW),
        Err(Denial::WrongPhase)
    );
    assert!(authorize_pair(accepted, pair(accepted), NOW).is_ok());
    assert_eq!(
        decide(
            accepted,
            offer,
            pair(accepted),
            manager(offer.to),
            Decision::Accept,
            NOW
        ),
        Err(Denial::Changed)
    );
    Ok(())
}

#[test]
fn transfer_and_opt_out_invalidate_pair_but_withdrawal_remains_possible() -> Result<(), Denial> {
    let offer = Offer {
        status: Status::Accepted,
        revision: 2,
        ..offer()
    };
    let proof = pair(offer);
    let revoked = PairProof {
        to: Current {
            partnerships_enabled: false,
            ..proof.to
        },
        ..proof
    };
    assert_eq!(authorize_pair(offer, revoked, NOW), Err(Denial::Stale));
    let withdrawn = decide(
        offer,
        offer,
        revoked,
        manager(offer.from),
        Decision::Withdraw,
        NOW,
    )?;
    assert_eq!(withdrawn.status, Status::Withdrawn);
    let transferred = PairProof {
        to: current(Party {
            controller: 99,
            ..offer.to
        }),
        ..proof
    };
    assert_eq!(
        authorize_pair(offer, transferred, NOW),
        Err(Denial::WrongScope)
    );
    Ok(())
}

#[test]
fn expired_offer_and_recipient_block_are_distinct() -> Result<(), Denial> {
    let expired = Offer {
        expires_at: NOW,
        ..offer()
    };
    assert_eq!(expired.effective_status(NOW), Status::Expired);
    assert_eq!(
        decide(
            expired,
            expired,
            pair(expired),
            manager(expired.to),
            Decision::Accept,
            NOW
        ),
        Err(Denial::Expired)
    );
    let blocked = decide(
        expired,
        expired,
        pair(expired),
        manager(expired.to),
        Decision::Block,
        NOW,
    )?;
    assert_eq!(blocked.status, Status::Blocked);
    Ok(())
}

#[test]
fn discovery_filters_hidden_blocked_unwilling_and_nonmatching() -> Result<(), Denial> {
    let a = name("first_group")?;
    let b = name("second_group")?;
    let c = name("third_group")?;
    let d = name("fourth_group")?;
    let e = name("fifth_group")?;
    let f = name("sixth_group")?;
    let source = row(party(1), "first-group", &a);
    let target = row(party(2), "second-group", &b);
    let mut hidden = row(party(3), "third-group", &c);
    hidden.entry.snapshot.settings.directory = false;
    let blocked = row(party(4), "fourth-group", &d);
    let unwilling = row(party(5), "fifth-group", &e);
    let mut foreign = row(party(6), "sixth-group", &f);
    foreign.entry.taxonomy.genres = &[9];
    let candidates = [
        Candidate {
            row: &hidden,
            current: current(party(3)),
            blocked_either_way: false,
            overlap: None,
        },
        Candidate {
            row: &blocked,
            current: current(party(4)),
            blocked_either_way: true,
            overlap: None,
        },
        Candidate {
            row: &unwilling,
            current: Current {
                receive_offers: false,
                ..current(party(5))
            },
            blocked_either_way: false,
            overlap: None,
        },
        Candidate {
            row: &foreign,
            current: current(party(6)),
            blocked_either_way: false,
            overlap: None,
        },
        Candidate {
            row: &target,
            current: current(party(2)),
            blocked_either_way: false,
            overlap: None,
        },
    ];
    let result = discover(&input(&source, &candidates), 1, NOW)?;
    assert!(result.measured.is_empty());
    assert_eq!(result.thematic.len(), 1);
    assert_eq!(result.thematic[0].card.id, 2);
    assert_eq!(result.thematic[0].overlap, ResultView::Unavailable);
    Ok(())
}

fn subject(id: u8) -> overlap::Observation {
    overlap::Observation {
        pseudonym: [id; 16],
        consent_current: true,
        verified_link_if_required: true,
    }
}

#[test]
fn observed_overlap_comes_only_from_exact_aud003_scope_and_privacy_gate() -> Result<(), Denial> {
    let a = name("first_group")?;
    let b = name("second_group")?;
    let source = row(party(1), "first-group", &a);
    let target = row(party(2), "second-group", &b);
    let key = overlap::Key {
        environment: 1,
        left: overlap::Entity::Community(party(1).scope),
        right: overlap::Entity::Community(party(2).scope),
        period: key().period,
        definition_revision: 1,
        policy_revision: 2,
        comparison_id: 5,
    };
    let access = overlap::Access {
        key,
        actor_id: party(1).controller,
        authorized: true,
        left_opt_in: true,
        right_opt_in: true,
        consent_policy_approved: true,
        security_privacy_reviewed: true,
        history_aware_release: true,
        minimum_cell: 2,
        observed_at: 15,
        valid_until: 25,
    };
    let left_rows = [subject(1), subject(2), subject(3), subject(4)];
    let right_rows = [subject(3), subject(4), subject(5), subject(6), subject(7)];
    let left = overlap::Batch {
        key,
        entity: key.left,
        coverage: Coverage::Complete,
        definition_compatible: true,
        observed_at: 15,
        valid_until: 25,
        subjects: &left_rows,
    };
    let right = overlap::Batch {
        entity: key.right,
        subjects: &right_rows,
        ..left
    };
    let candidates = [Candidate {
        row: &target,
        current: current(party(2)),
        blocked_either_way: false,
        overlap: Some(Comparison {
            key,
            access,
            left: &left,
            right: &right,
        }),
    }];
    let result = discover(&input(&source, &candidates), 1, NOW)?;
    let ResultView::Observed(value) = result.measured[0].overlap else {
        return Err(Denial::Invalid);
    };
    assert_eq!(value.right_only, 3);
    assert_eq!(value.intersection, 2);
    let candidates = [Candidate {
        row: &target,
        current: current(party(2)),
        blocked_either_way: false,
        overlap: Some(Comparison {
            key,
            access: overlap::Access {
                history_aware_release: false,
                ..access
            },
            left: &left,
            right: &right,
        }),
    }];
    let denied = discover(&input(&source, &candidates), 1, NOW)?;
    assert!(denied.measured.is_empty());
    assert_eq!(denied.thematic[0].overlap, ResultView::Unavailable);
    Ok(())
}

#[test]
fn discovery_requires_current_manager_and_rejects_duplicate_candidates() -> Result<(), Denial> {
    let a = name("first_group")?;
    let b = name("second_group")?;
    let source = row(party(1), "first-group", &a);
    let target = row(party(2), "second-group", &b);
    let candidates = [
        Candidate {
            row: &target,
            current: current(party(2)),
            blocked_either_way: false,
            overlap: None,
        },
        Candidate {
            row: &target,
            current: current(party(2)),
            blocked_either_way: false,
            overlap: None,
        },
    ];
    assert_eq!(
        discover(&input(&source, &candidates), 1, NOW),
        Err(Denial::Duplicate)
    );
    let mut discovery = input(&source, &[]);
    discovery.manager.authorized = false;
    assert_eq!(discover(&discovery, 1, NOW), Err(Denial::Unauthorized));
    Ok(())
}
