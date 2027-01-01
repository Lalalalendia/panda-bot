# GUARD-COMPLAINTS-01 — local reports and warning accounting

Package 16, partial PROMO-GUARD-014 and PROMO-GUARD-012.
[Reports](https://app.notion.com/p/44832a84beec818bb610d2f9c9eccda2) ·
[Warnings](https://app.notion.com/p/44832a84beec81438588db490ffaa440).

## Reports

Trusted adapter validates Telegram reporter, exact community/environment,
current policy and current or independently justified past membership.
Ordinary participant does not need a TOR account. A case is keyed by exact
community and message ID, with server-generated ID and pinned observed
revision/evidence reference. No arbitrary target from text. Missing history
can create an Unverified case for review, not a confirmed violation.
An independently verified, current evidence snapshot and explicit moderator
reason can reconcile a changed revision or an unverified source; the
previous version/evidence remains in TOR audit. Missing/expired evidence
cannot confirm a violation. No guessed author or silent evidence replacement.

A reporter/category can submit once per open case, a stricter v1 dedup rule
than a rolling-window-only rule. Other reporters merge into the same case;
never count them as confirmed violations. Complete authoritative rolling
rate snapshot, configurable per-reporter limit, and at most 64 report rows
per case. The adapter must enforce durable uniqueness of case, report ID
and rate reservation atomically across concurrent cases; this library only
checks supplied snapshots. Per-community anti-abuse limits, spam queue
protection, persistence/retention and production tuning are still required.
Closed cases do not automatically reopen. Policy-change migration of open
cases requires explicit reconciliation (not implemented in this slice).

New -> Review -> Resolved/Rejected; withdrawal affects only the reporter's
own row, all withdrawn closes case. Dedicated ReviewReports capability
requires current explicit TOR delegation and Telegram admin status, only
owner/moderator role. No self-review of a report or target. It does not grant
Warn, Delete, Mute or other permissions. A participant sees only their own
neutral status (received/review/completed/withdrawn), not reporter IDs,
evidence, count or sanction details. Review view excludes reporter
identities; evidence is a protected reference. No public complaint messages,
polls, voting-based bans or external delivery. Actual access enforcement,
private notification routing and UI remain in TOR/Panda runtime.

## Warnings

Only a confirmed, committed case resolution with independent evidence
and reason may be used here. No warning from raw detector findings, report
counts or a rejected case. A separate current Warn grant is required.
Per-community per-user warning ledger, bounded to 256 retained records,
one per canonical decision/object; replay is idempotent and conflicting
identity fails. Allowed violation types, finite lifetime and optional
threshold/next review measure supplied by owner policy, not production
defaults. Active count is derived from immutable issue/expiry and
correction records. Prior policy warnings remain visible while active;
only current-policy cohort counts toward new threshold (conservative v1).
Never apply new thresholds retrospectively. Policy rules must be immutable
within a revision; production TOR validates authoritative versions.

At a below-to-at/above threshold crossing reserve one review intent keyed
by triggering decision. No automatic sanction. Before adding a warning,
reconcile old pending intent using previous active count. Expiry,
revocation/reconsideration, disabled policy or revision change cancels
unsent intent or marks in-flight/confirmed/unknown outcome for separate
review. Preserve history and never blindly retry. External effect enum
models correlated authoritative state, not action execution; one
unresolved reservation blocks a new one. Durable action/attempt IDs,
receipts, audit, permission/target checks, sanction restoration, resolving
old reservations and appeal orchestration remain pending. A confirmed
case is not proof of current Telegram target or dispatch rights.

## Reuse and validation

Directly reuse Guard Policy scope, grants, authorization and Warn
capability. Inspected [cbbldtgthr/telegram-community-bots, 30fdec92](https://github.com/cbbldtgthr/telegram-community-bots/tree/30fdec92577b7ecbb23a93c236cb6b490ec6ec13):
Go bot/main.go implements public /kick poll by username and sets
is_anonymous=false, despite README's anonymous poll wording. Rust
version has AnonPoll dialogue state but no connected moderation execution
in inspected dispatcher. License metadata absent; no source text copied.
Public voting, guessed username targets and majority-vote sanction were
not transferred. No new dependencies.

Synthetic tests exercise actor/scope, rate/dedup/merge, conflicting evidence,
review capability, withdrawal, unknown evidence, capacity, warning
deduplication, thresholds, expiry, policy changes, correction, disabled
state, in-flight/unknown effects and isolation. Actual database
transactions, canonical IDs across cases, restart, permission revocation
race, privacy policy, access controls, protected evidence encryption
and retention/deletion, notification receipts, appeals, real load/live
acceptance are not implemented or verified here.
