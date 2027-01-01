# GUARD-RAID-01 — bounded community incident evaluator

Package 15, PROMO-GUARD-009.
[Requirements](https://app.notion.com/p/44832a84beec81bdb87cd71b96df145d).

## Input and aggregation

A pure evaluator consumes an authoritative complete per-community time window
and the stored state, with no network calls or persistent database of its own.
TOR/inbox must assemble distinct canonical request and membership-episode IDs,
reviewed local violation facts (not weak signals or delivery failures), and
stable group-level campaign IDs from the repeat detector. Never count a request
as a join; an externally approved request produces a separate observed join.
Replays of the same kind/ID with identical data count once; conflicting data
defer. Several reviewed violations by one person count as one violating user.
Campaigns are anonymous aggregate hints, not individual violations. Only active
review/automatic detector facts may contribute to an escalation; the adapter
must not promote observe-only signals. No shared-memory dependency or raw text.

A bounded snapshot of at most 4096 facts within a window of at most one day
uses typed sets/maps. A complete window ends at the supplied current time;
foreign scope, old policy, invalid timestamps, capacity and conflicts defer.
Historical baseline must be comparable, nonoverlapping, same policy and
window length, at most seven days old relative to the window start.
No baseline or a noncomparable baseline can produce an alert, not automatic
strengthening. Production thresholds and baseline methodology are provisional.

## Incident lifecycle

Normal -> Suspected -> Enhanced -> Recovery -> Normal. Initial alert may
come from a burst of joins/requests, reviewed local violations or campaigns.
Automatic strengthening requires abnormal burst against comparable baseline,
enough distinct reviewed violating users AND independent grouped campaign hints,
with corroboration in two overlapping complete windows separated by the
configured confirmation time. A weak-only observation clears corroboration.
A legitimate publicity spike alone never strengthens checks. Owner-enabled
automatic mode and fresh authority for newcomer-only checks are required.
No per-message RaidPattern or ban, no permission/invite mutation, no automated
decline or global lockdown. Enhanced means a proposal to apply a previously
approved reversible newcomer verification policy, not a command.

Initial incident receives a stable per-community ID from the next monotonic
state version. All proposals carry the new version and policy revision.
Repeated evaluation of the same stored state yields the same proposal;
the durable adapter must CAS the old state and deduplicate notifications by
community and incident ID, not issue a notification for every event.
No automatic extension: expiry is fixed from initial suspicion. Evidence
loss, revoked rights, disabled policy and coverage gap end strengthening
and start a finite cooldown. No timer changes Telegram permissions.
During cooldown no fresh automatic escalation; new incident after cooldown.
Owner-only manual pause of raid escalation or manual newcomer enhancement
has explicit expiry; manual End enters recovery. No bypass of unrelated
Guard checks. Manual transitions also require current Configure delegation,
verified scope, enabled policy and explicit owner permission. Owner may choose
a new bounded manual duration; automatic transitions never extend it.

## Restart and integration boundary

State is a plain value intended for authoritative durable storage; this PR
does NOT add storage or an inbox adapter. Re-evaluating the persisted state
after restart yields expiry/recovery or the same logical transition.
Persist state, policy version, incident/audit/outbox atomically before
notification or any effect. Evaluate on periodic ticks and authority/coverage
changes, even without events. A stored Enhanced phase alone is not execution
authority: fail closed on invalid scope/state, loss of adapter or stale rights,
and revalidate every actual newcomer-only check before applying it. If an
external administrator changes settings, do not roll them back; reconcile
manually. Native admission deadlines are not handled by this evaluator.

## Reuse and tests

Reused existing Guard policy authorization and canonical scope; consumes
campaign aggregates derived from GUARD-REPEAT-01. Reviewed MIT
[telegram-antispam-shield src/history.rs:129](https://github.com/privatekey7/telegram-antispam-shield/blob/659b2fbd4e4feaf7415224aa74233d7aa7d4c9f1/src/history.rs#L129):
join-echo suppression and expiry are useful, but a fixed duplicate time
window cannot identify genuine membership episodes. Use stable IDs instead.
Reviewed [old bot](https://github.com/Lalalalendia/bot/tree/ff30fb6469fb77b7de947791328fae9277bf62f4)
join handling; direct lockdown declines/bans not copied. No external code
copied here or new dependencies. Tests exercise legitimate bursts, request
identity, corroboration, baseline, modes, deadlines, cooldown, loss of
coverage, capacity, isolation, rights, manual override and restart using
stored value. No measured quality, actual durable restart, runtime admission,
load or live acceptance claimed.
