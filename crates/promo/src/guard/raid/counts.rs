use std::collections::{BTreeMap, BTreeSet};

use super::{Config, Counts, Kind, Problem, Window, MAX_FACTS};

pub(super) fn measure(config: Config, window: Window<'_>, now: u64) -> Result<Counts, Problem> {
    if !window.complete || window.end != now || window.start.checked_add(config.window) != Some(now)
    {
        return Err(Problem::Coverage);
    }
    if window.facts.len() > MAX_FACTS {
        return Err(Problem::Capacity);
    }
    let mut identities = BTreeMap::new();
    let mut requests = BTreeSet::new();
    let mut joins = BTreeSet::new();
    let mut violations = BTreeSet::new();
    let mut campaigns = BTreeSet::new();
    for fact in window.facts {
        if fact.community != config.community || fact.policy_revision != config.policy_revision {
            return Err(Problem::Scope);
        }
        if fact.at <= window.start || fact.at > window.end || fact.id == 0 {
            return Err(Problem::Coverage);
        }
        if let Some(previous) = identities.insert((fact.kind, fact.id), *fact) {
            if previous != *fact {
                return Err(Problem::Conflict);
            }
            continue;
        }
        match fact.kind {
            Kind::Request | Kind::Join | Kind::ConfirmedViolation if fact.user_id == 0 => {
                return Err(Problem::Coverage);
            }
            Kind::Request => {
                requests.insert(fact.id);
            }
            Kind::Join => {
                joins.insert(fact.id);
            }
            Kind::ConfirmedViolation => {
                violations.insert(fact.user_id);
            }
            Kind::Campaign if fact.user_id != 0 => return Err(Problem::Coverage),
            Kind::Campaign => {
                campaigns.insert(fact.id);
            }
            Kind::Other => {}
        }
    }
    let mut result = Counts {
        requests: requests.len(),
        joins: joins.len(),
        violating_users: violations.len(),
        campaigns: campaigns.len(),
        ..Counts::default()
    };
    result.burst =
        result.joins >= config.join_threshold || result.requests >= config.request_threshold;
    if let Some(baseline) = window.baseline {
        if baseline.community != config.community
            || baseline.policy_revision != config.policy_revision
            || baseline.window != config.window
            || baseline.end > window.start
            || baseline.end < baseline.window
            || window.start - baseline.end > 7 * 86400
            || baseline.expected_joins > MAX_FACTS
            || baseline.expected_requests > MAX_FACTS
        {
            return Err(Problem::Coverage);
        }
        if baseline.comparable {
            result.abnormal = (result.joins >= config.join_threshold
                && result.joins >= baseline.expected_joins.max(1) * config.baseline_ratio)
                || (result.requests >= config.request_threshold
                    && result.requests
                        >= baseline.expected_requests.max(1) * config.baseline_ratio);
        }
    }
    // A burst alone, including a popular book launch, is never strong evidence.
    // Request/entry counts are one family; repeated content and reviewed local
    // violations are separate. Require a comparable abnormal burst AND local
    // reviewed violations for automatic strengthening.
    result.corroborated = result.abnormal
        && result.violating_users >= config.violation_threshold
        && result.campaigns >= config.campaign_threshold;
    Ok(result)
}
