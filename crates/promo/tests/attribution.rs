use panda_promo::{
    attribution::{
        own_referral_url, plan_issue, resolve_campaign, AliasPrefix, Campaign, CampaignId, Denial,
        IssueProof, PublicUsername, ReferralLink, ReferralProof, ResolveProof, Target, TargetProof,
    },
    book_card::PublicOrigin,
    community::Scope,
};

const NOW: u64 = 20;

fn origin() -> Result<PublicOrigin, Denial> {
    PublicOrigin::from_config("https://books.example").ok_or(Denial::Invalid)
}

fn referral() -> ReferralProof<'static> {
    ReferralProof {
        owner_id: 12,
        actor_id: 12,
        code: "abCD_123",
        active_default_reader_code: true,
        session_authorized: true,
        resolved_alias: Some((AliasPrefix::Go, "reader-12")),
        public_book_id: Some(8),
        observed_at: 15,
        valid_until: 25,
    }
}

fn campaign() -> Result<Campaign, Denial> {
    Ok(Campaign {
        id: CampaignId::parse("pc_abcdefghijklmnopqrstuvwxyz").ok_or(Denial::Invalid)?,
        source: Scope {
            environment: 1,
            bot_id: 7,
            chat_id: -100,
        },
        owner_id: 12,
        placement_id: 4,
        revision: 1,
        target: Target::Book(8),
        active: true,
    })
}

fn issue(campaign: Campaign) -> IssueProof {
    IssueProof {
        campaign,
        actor_id: campaign.owner_id,
        community_revision: 3,
        session_authorized: true,
        can_issue: true,
        confirmed: true,
        observed_at: 15,
        valid_until: 25,
    }
}

fn target(campaign: Campaign) -> TargetProof<'static> {
    TargetProof {
        target: campaign.target,
        public_verified: true,
        approved: true,
        username: None,
        observed_at: 15,
        valid_until: 25,
    }
}

fn resolve(campaign: Campaign) -> ResolveProof {
    ResolveProof {
        campaign,
        source_current: true,
        observed_at: 15,
        valid_until: 25,
    }
}

#[test]
fn existing_referral_paths_and_exact_alias_are_preserved() -> Result<(), Denial> {
    let origin = origin()?;
    let proof = referral();
    assert_eq!(
        own_referral_url(&origin, &proof, ReferralLink::Registration, NOW)?,
        "https://books.example/r/abCD_123"
    );
    assert_eq!(
        own_referral_url(&origin, &proof, ReferralLink::Book(8), NOW)?,
        "https://books.example/books/8?ref=abCD_123"
    );
    assert_eq!(
        own_referral_url(
            &origin,
            &proof,
            ReferralLink::Alias {
                prefix: AliasPrefix::Go,
                alias: "reader-12"
            },
            NOW,
        )?,
        "https://books.example/go/reader-12"
    );
    assert_eq!(
        own_referral_url(
            &origin,
            &proof,
            ReferralLink::Alias {
                prefix: AliasPrefix::Promo,
                alias: "reader-12"
            },
            NOW,
        ),
        Err(Denial::Invalid)
    );
    Ok(())
}

#[test]
fn foreign_or_inactive_referral_and_hidden_book_denied() -> Result<(), Denial> {
    let origin = origin()?;
    let proof = referral();
    assert_eq!(
        own_referral_url(&origin, &proof, ReferralLink::Book(9), NOW),
        Err(Denial::Unavailable)
    );
    for proof in [
        ReferralProof {
            actor_id: 99,
            ..referral()
        },
        ReferralProof {
            session_authorized: false,
            ..referral()
        },
        ReferralProof {
            active_default_reader_code: false,
            ..referral()
        },
    ] {
        assert_eq!(
            own_referral_url(&origin, &proof, ReferralLink::Registration, NOW),
            Err(Denial::Unauthorized)
        );
    }
    assert_eq!(
        own_referral_url(&origin, &proof, ReferralLink::Registration, 25),
        Err(Denial::Stale)
    );
    Ok(())
}

#[test]
fn invalid_code_alias_and_campaign_input_cannot_inject_url() -> Result<(), Denial> {
    let origin = origin()?;
    for code in [
        "abc?ref=other",
        "abc/def",
        "abc%2Fdef",
        "abc def",
        "abc",
        "кириллица",
    ] {
        let proof = ReferralProof { code, ..referral() };
        assert_eq!(
            own_referral_url(&origin, &proof, ReferralLink::Registration, NOW),
            Err(Denial::Invalid)
        );
    }
    for alias in ["admin", "a/b", "abc?x=1", "Admin", "a..b", "%2f"] {
        let proof = ReferralProof {
            resolved_alias: Some((AliasPrefix::Go, alias)),
            ..referral()
        };
        assert_eq!(
            own_referral_url(
                &origin,
                &proof,
                ReferralLink::Alias {
                    prefix: AliasPrefix::Go,
                    alias
                },
                NOW
            ),
            Err(Denial::Invalid)
        );
    }
    for raw in [
        "abCD_123",
        "pc_abc",
        "pc_ABCDEFGHIJKLMNOPQRSTUVWXYZ",
        "pc_abcdefghijklmnopqrstuvwxy/",
        "pc_abcdefghijklmnopqrstuvwxy1",
    ] {
        assert!(CampaignId::parse(raw).is_none());
    }
    Ok(())
}

#[test]
fn campaign_issuance_is_exact_and_does_not_replace_collision() -> Result<(), Denial> {
    let origin = origin()?;
    let campaign = campaign()?;
    let proof = issue(campaign);
    let plan = plan_issue(&origin, campaign, proof, &target(campaign), None, NOW)?;
    assert_eq!(plan.destination_url, "https://books.example/books/8");
    assert_eq!(
        plan.campaign.id.public_value(),
        "pc_abcdefghijklmnopqrstuvwxyz"
    );
    assert_eq!(plan.expected_community_revision, 3);
    assert_eq!(
        plan_issue(
            &origin,
            campaign,
            proof,
            &target(campaign),
            Some(campaign),
            NOW
        ),
        Err(Denial::Duplicate)
    );
    let changed = Campaign {
        placement_id: 9,
        ..campaign
    };
    assert_eq!(
        plan_issue(&origin, changed, proof, &target(changed), None, NOW),
        Err(Denial::WrongScope)
    );
    for proof in [
        IssueProof {
            actor_id: 99,
            ..proof
        },
        IssueProof {
            can_issue: false,
            ..proof
        },
        IssueProof {
            confirmed: false,
            ..proof
        },
    ] {
        assert_eq!(
            plan_issue(&origin, campaign, proof, &target(campaign), None, NOW),
            Err(Denial::Unauthorized)
        );
    }
    Ok(())
}

#[test]
fn revoked_or_unavailable_campaign_never_resolves() -> Result<(), Denial> {
    let origin = origin()?;
    let campaign = campaign()?;
    let proof = resolve(campaign);
    assert_eq!(
        resolve_campaign(&origin, campaign.id, proof, &target(campaign), NOW)?,
        "https://books.example/books/8"
    );
    let revoked = ResolveProof {
        source_current: false,
        ..proof
    };
    assert_eq!(
        resolve_campaign(&origin, campaign.id, revoked, &target(campaign), NOW),
        Err(Denial::Revoked)
    );
    let hidden = TargetProof {
        public_verified: false,
        ..target(campaign)
    };
    assert_eq!(
        resolve_campaign(&origin, campaign.id, proof, &hidden, NOW),
        Err(Denial::Unavailable)
    );
    let foreign = TargetProof {
        target: Target::Book(9),
        ..target(campaign)
    };
    assert_eq!(
        resolve_campaign(&origin, campaign.id, proof, &foreign, NOW),
        Err(Denial::WrongScope)
    );
    assert_eq!(
        resolve_campaign(&origin, campaign.id, proof, &target(campaign), 25),
        Err(Denial::Stale)
    );
    Ok(())
}

#[test]
fn telegram_destination_is_canonical_and_not_a_private_invite() -> Result<(), Denial> {
    let origin = origin()?;
    let original = campaign()?;
    let campaign = Campaign {
        target: Target::Telegram(original.source),
        ..original
    };
    let username = PublicUsername::parse("Book_Group").ok_or(Denial::Invalid)?;
    let proof = TargetProof {
        username: Some(&username),
        ..target(campaign)
    };
    assert_eq!(
        resolve_campaign(&origin, campaign.id, resolve(campaign), &proof, NOW)?,
        "https://t.me/book_group"
    );
    assert_eq!(
        resolve_campaign(
            &origin,
            campaign.id,
            resolve(campaign),
            &target(campaign),
            NOW
        ),
        Err(Denial::Unavailable)
    );
    for raw in [
        "https://t.me/book_group",
        "+InviteHash",
        "joinchat",
        "addstickers",
        "book_group/1",
        "@book_group",
        "book_group?start=x",
    ] {
        assert!(PublicUsername::parse(raw).is_none());
    }
    let foreign = Campaign {
        target: Target::Telegram(Scope {
            chat_id: -200,
            ..campaign.source
        }),
        ..campaign
    };
    assert_eq!(
        resolve_campaign(&origin, foreign.id, resolve(foreign), &target(foreign), NOW),
        Err(Denial::WrongScope)
    );
    Ok(())
}
