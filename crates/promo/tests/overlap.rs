use panda_promo::{
    audience::{Denial, Period, MAX_FACTS},
    community::Scope,
    conversion_report::Coverage,
    overlap::{compare, Access, Batch, Entity, Fraction, Key, Observation, ResultView},
};

const NOW: u64 = 20;

fn fixture() -> (Key, Access) {
    let key = Key {
        environment: 1,
        left: Entity::Community(Scope {
            environment: 1,
            bot_id: 7,
            chat_id: -100,
        }),
        right: Entity::Book(8),
        period: Period {
            from: 10,
            until: 18,
        },
        definition_revision: 2,
        policy_revision: 3,
        comparison_id: 4,
    };
    (
        key,
        Access {
            key,
            actor_id: 12,
            authorized: true,
            left_opt_in: true,
            right_opt_in: true,
            consent_policy_approved: true,
            security_privacy_reviewed: true,
            history_aware_release: true,
            minimum_cell: 2,
            observed_at: 19,
            valid_until: 25,
        },
    )
}

fn subject(id: u8) -> Observation {
    Observation {
        pseudonym: [id; 16],
        consent_current: true,
        verified_link_if_required: true,
    }
}

fn batch(key: Key, entity: Entity, subjects: &[Observation]) -> Batch<'_> {
    Batch {
        key,
        entity,
        coverage: Coverage::Complete,
        definition_compatible: true,
        observed_at: 19,
        valid_until: 25,
        subjects,
    }
}

fn view(
    key: Key,
    access: Access,
    a: &[Observation],
    b: &[Observation],
) -> Result<ResultView, Denial> {
    compare(
        key,
        access,
        &batch(key, key.left, a),
        &batch(key, key.right, b),
        NOW,
    )
}

#[test]
fn exact_observed_overlap_and_directional_denominators() -> Result<(), Denial> {
    let (key, access) = fixture();
    let a = [subject(1), subject(2), subject(3), subject(4), subject(4)];
    let b = [subject(3), subject(4), subject(5), subject(6), subject(7)];
    let ResultView::Observed(value) = view(key, access, &a, &b)? else {
        return Err(Denial::Invalid);
    };
    assert_eq!(value.left_observed, 4);
    assert_eq!(value.right_observed, 5);
    assert_eq!(value.intersection, 2);
    assert_eq!(value.left_only, 2);
    assert_eq!(value.right_only, 3);
    assert_eq!(
        value.jaccard,
        Fraction {
            numerator: 2,
            denominator: 7
        }
    );
    assert_eq!(
        value.left_overlap,
        Fraction {
            numerator: 2,
            denominator: 4
        }
    );
    assert_eq!(
        value.right_overlap,
        Fraction {
            numerator: 2,
            denominator: 5
        }
    );
    Ok(())
}

#[test]
fn complementary_suppression_hides_all_cells_and_denominators() -> Result<(), Denial> {
    let (key, access) = fixture();
    let a = [subject(1), subject(2), subject(3), subject(4)];
    let b = [subject(3), subject(4), subject(5)];
    assert_eq!(view(key, access, &a, &b)?, ResultView::Suppressed);
    assert_eq!(view(key, access, &a, &[])?, ResultView::Suppressed);
    assert_eq!(view(key, access, &a, &a)?, ResultView::Suppressed);
    Ok(())
}

#[test]
fn withdrawal_or_unverified_link_excluded_from_both_cells() -> Result<(), Denial> {
    let (key, access) = fixture();
    let a = [
        subject(1),
        subject(2),
        subject(3),
        subject(4),
        subject(8),
        subject(9),
    ];
    let b = [
        subject(3),
        subject(4),
        subject(5),
        subject(6),
        subject(8),
        Observation {
            consent_current: false,
            ..subject(8)
        },
        Observation {
            verified_link_if_required: false,
            ..subject(9)
        },
    ];
    let ResultView::Observed(value) = view(key, access, &a, &b)? else {
        return Err(Denial::Invalid);
    };
    assert_eq!(value.left_observed, 4);
    assert_eq!(value.right_observed, 4);
    assert_eq!(value.intersection, 2);
    Ok(())
}

#[test]
fn incompatible_or_partial_coverage_is_unavailable_not_disjoint() -> Result<(), Denial> {
    let (key, access) = fixture();
    let left = batch(key, key.left, &[]);
    for right in [
        Batch {
            coverage: Coverage::Partial,
            ..batch(key, key.right, &[])
        },
        Batch {
            definition_compatible: false,
            ..batch(key, key.right, &[])
        },
    ] {
        assert_eq!(
            compare(key, access, &left, &right, NOW)?,
            ResultView::Unavailable
        );
    }
    Ok(())
}

#[test]
fn mutual_opt_in_security_review_and_differencing_gate_required() {
    let (key, access) = fixture();
    for auth in [
        Access {
            left_opt_in: false,
            ..access
        },
        Access {
            right_opt_in: false,
            ..access
        },
        Access {
            consent_policy_approved: false,
            ..access
        },
        Access {
            security_privacy_reviewed: false,
            ..access
        },
        Access {
            history_aware_release: false,
            ..access
        },
        Access {
            minimum_cell: 1,
            ..access
        },
    ] {
        assert_eq!(view(key, auth, &[], &[]), Err(Denial::PrivacyBlocked));
    }
    assert_eq!(
        view(
            key,
            Access {
                authorized: false,
                ..access
            },
            &[],
            &[]
        ),
        Err(Denial::Unauthorized)
    );
}

#[test]
fn foreign_comparison_or_watermark_rejected() {
    let (key, access) = fixture();
    let other = Key {
        comparison_id: 99,
        ..key
    };
    assert_eq!(
        compare(
            key,
            access,
            &batch(other, key.left, &[]),
            &batch(key, key.right, &[]),
            NOW
        ),
        Err(Denial::WrongScope)
    );
    let right = Batch {
        observed_at: 18,
        ..batch(key, key.right, &[])
    };
    assert_eq!(
        compare(key, access, &batch(key, key.left, &[]), &right, NOW),
        Err(Denial::Stale)
    );
}

#[test]
fn zero_pseudonym_and_overbudget_input_rejected() {
    let (key, access) = fixture();
    assert_eq!(view(key, access, &[subject(0)], &[]), Err(Denial::Invalid));
    let rows = vec![subject(1); MAX_FACTS + 1];
    assert_eq!(view(key, access, &rows, &[]), Err(Denial::OverBudget));
}
