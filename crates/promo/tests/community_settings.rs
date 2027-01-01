use panda_promo::community::Scope;
use panda_promo::community_settings::{
    plan_link, plan_setting, plan_unlink, revalidate_link, Authority, BookEvidence, BookLink,
    Denial, LinkKind, Selection, Setting, Settings, Snapshot,
};

const NOW: u64 = 20;

fn fixture() -> (Snapshot, Authority, BookLink, BookEvidence) {
    let scope = Scope {
        environment: 1,
        bot_id: 7,
        chat_id: -100,
    };
    (
        Snapshot {
            scope,
            controller_id: 10,
            revision: 3,
            connected: true,
            selection: Selection::Thematic,
            settings: Settings::default(),
        },
        Authority {
            scope,
            account_id: 10,
            revision: 3,
            session_active: true,
            binding_active: true,
            telegram_admin: true,
            official_admin: false,
            observed_at: 15,
            valid_until: 25,
        },
        BookLink {
            scope,
            book_id: 8,
            selection: Selection::Thematic,
            kind: LinkKind::PublicSelection,
        },
        BookEvidence {
            scope,
            account_id: 10,
            revision: 3,
            book_id: 8,
            selection: Selection::Thematic,
            public_visible: true,
            within_selection: true,
            can_manage_book: false,
            observed_at: 15,
            valid_until: 25,
        },
    )
}

#[test]
fn all_modules_disabled_by_default() {
    let (state, _, _, _) = fixture();
    assert_eq!(
        state.settings,
        Settings {
            guard: false,
            showcase: false,
            autopost: false,
            directory: false,
        }
    );
}

#[test]
fn changing_guard_does_not_enable_advertising_or_directory() -> Result<(), Denial> {
    let (state, auth, _, _) = fixture();
    let plan = plan_setting(&state, &auth, 3, Setting::Guard, true, NOW)?;
    assert_eq!(
        plan.settings,
        Settings {
            guard: true,
            ..Settings::default()
        }
    );
    assert_eq!(plan.fence.expected, 3);
    assert_eq!(plan.fence.next, 4);
    assert_eq!(state.settings, Settings::default());
    Ok(())
}

#[test]
fn pause_only_one_module() -> Result<(), Denial> {
    let (mut state, auth, _, _) = fixture();
    state.settings = Settings {
        guard: true,
        showcase: true,
        autopost: true,
        directory: true,
    };
    let plan = plan_setting(&state, &auth, 3, Setting::Autopost, false, NOW)?;
    assert_eq!(
        plan.settings,
        Settings {
            autopost: false,
            ..state.settings
        }
    );
    Ok(())
}

#[test]
fn two_communities_are_independent() -> Result<(), Denial> {
    let (state, auth, _, _) = fixture();
    let mut other = state;
    other.scope.chat_id = -200;
    let plan = plan_setting(&state, &auth, 3, Setting::Showcase, true, NOW)?;
    assert_eq!(plan.fence.scope, state.scope);
    assert_eq!(other.settings, Settings::default());
    assert_eq!(
        plan_setting(&other, &auth, 3, Setting::Showcase, true, NOW),
        Err(Denial::ScopeMismatch)
    );
    Ok(())
}

#[test]
fn stale_parallel_edit_is_rejected() -> Result<(), Denial> {
    let (mut state, auth, _, _) = fixture();
    let plan = plan_setting(&state, &auth, 3, Setting::Guard, true, NOW)?;
    state.revision = plan.fence.next;
    state.settings = plan.settings;
    assert_eq!(
        plan_setting(&state, &auth, 3, Setting::Directory, true, NOW),
        Err(Denial::StaleRevision)
    );
    Ok(())
}

#[test]
fn foreign_owner_and_revoked_rights_are_denied() {
    let (state, auth, _, _) = fixture();
    for invalid in [
        Authority {
            account_id: 99,
            ..auth
        },
        Authority {
            session_active: false,
            ..auth
        },
        Authority {
            binding_active: false,
            ..auth
        },
        Authority {
            telegram_admin: false,
            ..auth
        },
    ] {
        assert_eq!(
            plan_setting(&state, &invalid, 3, Setting::Guard, true, NOW),
            Err(Denial::Unauthorized)
        );
    }
}

#[test]
fn official_settings_need_explicit_tor_authority() {
    let (mut state, mut auth, _, _) = fixture();
    state.selection = Selection::Official;
    assert_eq!(
        plan_setting(&state, &auth, 3, Setting::Directory, true, NOW),
        Err(Denial::Unauthorized)
    );
    auth.official_admin = true;
    assert!(plan_setting(&state, &auth, 3, Setting::Directory, true, NOW).is_ok());
}

#[test]
fn stale_evidence_and_disconnection_deny_changes() {
    let (mut state, auth, _, _) = fixture();
    assert_eq!(
        plan_setting(&state, &auth, 3, Setting::Guard, true, 25),
        Err(Denial::StaleEvidence)
    );
    state.connected = false;
    assert_eq!(
        plan_setting(&state, &auth, 3, Setting::Guard, true, NOW),
        Err(Denial::Disconnected)
    );
}

#[test]
fn no_op_does_not_increment_revision() {
    let (state, auth, _, _) = fixture();
    assert_eq!(
        plan_setting(&state, &auth, 3, Setting::Guard, false, NOW),
        Err(Denial::Unchanged)
    );
}

#[test]
fn revision_overflow_does_not_wrap() {
    let (mut state, mut auth, _, _) = fixture();
    state.revision = u64::MAX;
    auth.revision = u64::MAX;
    assert_eq!(
        plan_setting(&state, &auth, u64::MAX, Setting::Guard, true, NOW),
        Err(Denial::RevisionExhausted)
    );
}

#[test]
fn thematic_selection_does_not_require_book_ownership() -> Result<(), Denial> {
    let (state, auth, link, proof) = fixture();
    let plan = plan_link(&state, &auth, 3, link, None, &proof, NOW)?;
    assert!(plan.active);
    assert_eq!(plan.link.kind, LinkKind::PublicSelection);
    let managed = BookLink {
        kind: LinkKind::Managed,
        ..link
    };
    assert_eq!(
        plan_link(&state, &auth, 3, managed, None, &proof, NOW),
        Err(Denial::BookAuthorityMissing)
    );
    Ok(())
}

#[test]
fn team_scope_is_not_book_management_authority() {
    let (mut state, auth, mut link, mut proof) = fixture();
    state.selection = Selection::Team(50);
    link.selection = state.selection;
    proof.selection = state.selection;
    assert_eq!(
        plan_link(&state, &auth, 3, link, None, &proof, NOW),
        Err(Denial::OutsideSelection)
    );
    link.kind = LinkKind::Managed;
    assert_eq!(
        plan_link(&state, &auth, 3, link, None, &proof, NOW),
        Err(Denial::BookAuthorityMissing)
    );
    proof.can_manage_book = true;
    assert!(plan_link(&state, &auth, 3, link, None, &proof, NOW).is_ok());
}

#[test]
fn exact_book_scope_cannot_link_a_different_book() {
    let (mut state, auth, mut link, mut proof) = fixture();
    state.selection = Selection::Book(90);
    link.selection = state.selection;
    link.kind = LinkKind::Managed;
    proof.selection = state.selection;
    proof.can_manage_book = true;
    assert_eq!(
        plan_link(&state, &auth, 3, link, None, &proof, NOW),
        Err(Denial::OutsideSelection)
    );
}

#[test]
fn hidden_book_or_outside_scope_is_rejected() {
    let (state, auth, link, mut proof) = fixture();
    proof.public_visible = false;
    assert_eq!(
        plan_link(&state, &auth, 3, link, None, &proof, NOW),
        Err(Denial::BookUnavailable)
    );
    proof.public_visible = true;
    proof.within_selection = false;
    assert_eq!(
        plan_link(&state, &auth, 3, link, None, &proof, NOW),
        Err(Denial::OutsideSelection)
    );
}

#[test]
fn duplicates_and_conflicting_links_do_not_overwrite() {
    let (state, auth, link, proof) = fixture();
    assert_eq!(
        plan_link(&state, &auth, 3, link, Some(link), &proof, NOW),
        Err(Denial::Unchanged)
    );
    let managed = BookLink {
        kind: LinkKind::Managed,
        ..link
    };
    assert_eq!(
        plan_link(&state, &auth, 3, link, Some(managed), &proof, NOW),
        Err(Denial::LinkConflict)
    );
}

#[test]
fn many_to_many_links_remain_scoped() -> Result<(), Denial> {
    let (state, auth, link, proof) = fixture();
    let first = plan_link(&state, &auth, 3, link, None, &proof, NOW)?;
    let mut other = state;
    other.scope.chat_id = -300;
    let other_auth = Authority {
        scope: other.scope,
        ..auth
    };
    let other_link = BookLink {
        scope: other.scope,
        ..link
    };
    let other_proof = BookEvidence {
        scope: other.scope,
        ..proof
    };
    let second = plan_link(&other, &other_auth, 3, other_link, None, &other_proof, NOW)?;
    assert_eq!(first.link.book_id, second.link.book_id);
    assert_ne!(first.fence.scope, second.fence.scope);
    let next_book = BookLink {
        book_id: 9,
        ..link
    };
    let next_proof = BookEvidence {
        book_id: 9,
        ..proof
    };
    assert!(plan_link(&state, &auth, 3, next_book, None, &next_proof, NOW).is_ok());
    Ok(())
}

#[test]
fn proof_must_match_book_actor_scope_and_revision() {
    let (state, auth, link, proof) = fixture();
    for invalid in [
        BookEvidence {
            book_id: 99,
            ..proof
        },
        BookEvidence {
            account_id: 99,
            ..proof
        },
        BookEvidence {
            scope: Scope {
                chat_id: -123,
                ..proof.scope
            },
            ..proof
        },
    ] {
        assert_eq!(
            plan_link(&state, &auth, 3, link, None, &invalid, NOW),
            Err(Denial::ScopeMismatch)
        );
    }
    let stale = BookEvidence {
        revision: 2,
        ..proof
    };
    assert_eq!(
        plan_link(&state, &auth, 3, link, None, &stale, NOW),
        Err(Denial::StaleRevision)
    );
}

#[test]
fn transfer_or_expiry_invalidates_managed_link() {
    let (state, auth, mut link, mut proof) = fixture();
    link.kind = LinkKind::Managed;
    proof.can_manage_book = true;
    assert!(revalidate_link(&state, &auth, 3, link, &proof, NOW).is_ok());
    proof.can_manage_book = false;
    assert_eq!(
        revalidate_link(&state, &auth, 3, link, &proof, NOW),
        Err(Denial::BookAuthorityMissing)
    );
    proof.valid_until = NOW;
    assert_eq!(
        revalidate_link(&state, &auth, 3, link, &proof, NOW),
        Err(Denial::StaleEvidence)
    );
    assert_eq!(
        revalidate_link(&state, &auth, 2, link, &proof, NOW),
        Err(Denial::StaleRevision)
    );
}

#[test]
fn unlink_only_exact_relation_even_after_visibility_loss() -> Result<(), Denial> {
    let (state, auth, link, _) = fixture();
    let plan = plan_unlink(&state, &auth, 3, link.book_id, Some(link), NOW)?;
    assert!(!plan.active);
    assert_eq!(plan.link, link);
    assert_eq!(
        plan_unlink(&state, &auth, 3, 99, Some(link), NOW),
        Err(Denial::ScopeMismatch)
    );
    assert_eq!(
        plan_unlink(&state, &auth, 3, link.book_id, None, NOW),
        Err(Denial::LinkMissing)
    );
    Ok(())
}
