# GUARD-MEMORY-01 — consent-gated sharing and independent review

Package 16, partial PROMO-GUARD-011.
[Requirements](https://app.notion.com/p/44832a84beec811f80efdf971237c0c9).

## Scope and governance

Offline, central-internal domain model only. No database, personal-data
collection, cross-community profiling, search endpoint, transport or
Telegram actions. Local detectors continue independently on every
unavailable/disabled shared check. Sharing is disabled unless authoritative
central approval, privacy/retention approval, source publish opt-in and
recipient consume opt-in, verified connection, owner consent and privacy
notice all hold. Strict requires additional central approval. No real policy
approval is asserted by this module; trusted adapter must obtain and enforce
it before any real subject lookup or storage. Technical caps (365 days from
original confirmation, 60s maximum snapshot validity, 64 records per
subject read and bounded lookup rates) are provisional, not approved
production retention or rate defaults.

## Source and independent confirmation

Reuse committed GUARD-COMPLAINTS case resolution and fresh independent
evidence. Only confirmed individual Spam, Scam or Raid is eligible. Add
Raid as an explicit reviewed violation, never infer it from group-level
raid aggregates. Local bans, failed CAPTCHA, raw reports, local rules,
heuristic signals, text similarity, language/profile characteristics and
unverified authors are not source proof. Central grant is separate from
local ReviewShared; central reviewer cannot be the subject, reporter,
original case reviewer, source-change reviewer or sanction author.
Trusted TOR adapter must independently verify sanction-author conflicts,
actual individual abuse, current unrevoked decision and no pending dispute.
Case only yields private minimal provenance; no raw messages or reporter
identities exported. Record retains exact original case/message/decision
and revision internally; evidence is accessed separately through protected
TOR storage. Source policy changes invalidate prior-use eligibility.

## Read and modes

First authorize the exact verified live membership/request event
(community, subject, episode, event, current policy), narrow trusted service
grant, scope, complete rates and local exemptions. No arbitrary ID search,
bulk export, user history or local moderator search grant. Adapter must
atomically reserve distinct query event and community/subject rate before
reading, and load only the matching subject's minimal records centrally.
A repeated delivery uses the same durable reservation, not another lookup.
A complete current snapshot, exact record versions, current origin consent,
evidence and absence of dispute are required. Duplicate record/incident
identities cannot increase confidence or counts; conflicts and mixed
categories defer. Expired and revoked records have no influence. No
score, counts or source identifiers in projected Outcome.

Inform -> minimal category notification to authorized ReviewShared
moderator. Enhanced -> proposal of additional verification only.
Strict -> decline candidate only for exact current pending admission with
invite rights and private reason/appeal path. Existing member or missing
rights/appeal path yields review, never automatic ban. NoSignal does not
assert safety. Unavailable means local checks proceed independently.

Queued candidate is bound to the exact visit, local policy, central
policy/grant revision, epoch and complete snapshot version. Fresh permit
and snapshot must be loaded at handoff; recompute, reject any difference.
Pure recheck is not execution permission. Actual effect requires TOR durable
CAS, current Telegram request/rights recheck, decision/action/attempt IDs,
and authoritative receipts. Telegram has no request-generation CAS, so
ambiguous result is manual and not retried blindly.

## Dispute, review, erasure, backup restore

Central revoke/dispute and privacy erasure use separate verified
privileges even while sharing disabled. Linked local appeal can pause the
exact record used only through an authoritative decision-use relation and
central privilege. Pending dispute in the current origin view blocks use
before the transition is committed. A local moderator never changes a
foreign source record. A disputed record can be reconfirmed only with
fresh evidence, no outstanding dispute, another independent central
reviewer and the same original proof; no retention extension. A revoked
record cannot be reactivated. Changes return versioned proposals; durable
TOR must atomically advance a global invalidation epoch and record version,
append audit and invalidate all cached decisions/queued intents. Existing
effects are separate review; no automatic unban/rejoin.

Erasure yields only an opaque unlink/erase proposal and required new
epoch, not actual deletion. TOR must remove personal linkage, protected
evidence and derived caches according to approved rules, with privacy-safe
audit. Independent monotonic minimum epoch survives backup restore;
restored stale snapshot cannot be used until revocations, opt-outs and
deletion requests are reconciled. This does not implement backup replay
or prove legal compliance. No raw text, datasets or public blacklist.

## Reuse and remaining work

Directly reuse Guard Complaints' verified case, Guard Policy authorization
and local list result, and Guard Appeals' committed shared-derived case
correlation. Reviewed [privatekey7/telegram-antispam-shield, moderation.rs
at 659b2fbd](https://github.com/privatekey7/telegram-antispam-shield/blob/659b2fbd4e4feaf7415224aa74233d7aa7d4c9f1/src/moderation.rs):
its local standing/profile heuristics do not prove cross-community abuse.
No additional donor code or dependencies copied. Previous MIT reuse is
unchanged.

17 synthetic tests cover gate/consent, independent confirmation and
individual raid proof, evidence/expiry, three modes, live event binding,
rate/exemptions, dedup/ambiguity, stale/missing source, revoke/queue,
reconsideration, erasure/rollback fence, minimal moderator notice and
exact shared appeal linkage. Production remains blocked on approved
privacy/terms/retention, authoritative central reviewer identity,
persistence/CAS/unique provenance and anti-abuse reservations, protected
storage/key separation, erasure and backup replay, adapters, notices,
actual strict action recovery and load/live testing.
