# GUARD-APPEALS-01 — local appeal review and recovery

Package 16, partial PROMO-GUARD-015.
[Requirements](https://app.notion.com/p/44832a84beec8143bf90f3d2849ad8f7).

## Private filing and review

The trusted TOR adapter loads an immutable original local decision (case,
decision ID, revision, exact subject/community, original author, reason,
policy and measure), with an explicitly configured appeal deadline.
A verified current private Panda Promo identity is required; membership
or TOR account is not required. The opaque 128-bit handle is not proof
of identity. Handle generation, protected lookup, private transport and
statement storage are adapter responsibilities. No raw statements, reporter
identities or technical evidence in the participant projection. Reason IDs
must resolve to safe participant-facing reasons, not internal evidence.

One durable appeal per original decision revision/subject/community;
unique key, accepted submission IDs and rolling rate reservation must
commit atomically in TOR. Existing filing replay returns the same state
after identity verification, even after the initial filing deadline.
New filing requires a complete current rate snapshot. Maximum initial
window 365 days, up to 3 clarification rounds, and rate-window cap one
day/64 accepted: provisional bounds, not approved production defaults.
Clarification reply is bound to the exact state version, has a distinct
inbox ID and protected reference; replay cannot consume another round.
A filed appeal remains reviewable after the filing deadline. Retention and
clarification-response deadline require separate policy.

ReviewAppeals is a distinct capability for an owner/moderator with current
delegation and Telegram administrator status. Original author cannot
normally decide; owner-only fallback is allowed when authoritative facts
show no independent reviewer, with explicit audit reason. Escalation UI
is not implemented. Current grants and original decision/evidence must be
rechecked at resolution; newer original revision is stale. Review can
continue while Guard is disabled (not a new sanction). Uphold/amend needs
available evidence; missing/deleted/disputed evidence cannot support
uphold/amend but can support an explicit revocation. Original audit is not
rewritten. Amend is an accepted decision requiring separate manual
replacement review, never a new executable sanction in this module.

## Recovery

Appeal acceptance and effect recovery are separate. A revoked warning
proposes an atomic update to both the appeal and the existing warning
ledger, matching exact case/decision/subject/issuer/reason/timestamp and
policy. The reviewer must retain ReviewAppeals and separately authorized
ReviewReports; the existing warning correction cancels pending threshold
intent or flags already sent/uncertain consequences for review. Both
versions must CAS together in TOR. Already corrected or mismatched
warning requires reconciliation. No cross-chat or global correction.

External effects are represented by a fresh correlated original-effect
snapshot and TargetFacts. An undispatched original intent must be
cancelled in the authoritative outbox before recording cancellation.
Unknown/in-flight original effects are manual. Deletion or kick cannot
be undone/rejoin a participant here. A ban or mute requires exact local
sanction ownership, current generation, matching member state and rights,
no independent active restriction, and the existing Restore permission
validator. Restoration remains ManualOnly under Guard Policy. Ban review
specifies UnbanOnlyIfBanned (future wire only_if_banned=true); mute review
requires a verified baseline and separate permission reconciliation.
Neither is a Telegram payload or authority to dispatch. No auto-rejoin,
no invite issuance, no restoration of deleted messages.

An already reserved manual action has an attempt ID; confirmed, rejected
and unknown receipts remain distinct, correlated, replay-safe and never
auto-retried. A confirmed receipt does not prove current membership or
the ability to rejoin. All durable transitions, audit, CAS, receipt
authentication, dispatch revalidation, and safe user notifications are
outside this offline slice. Disabled Guard prevents external Restore
under the existing policy; authorized local warning correction is separate.
Manual states need human reconciliation.

For a shared-derived measure expose a central-review-needed flag. A local
appeal never mutates a shared source; GUARD-011 must provide authorized
central dispute/revocation and future-use invalidation. The flag is not
a global dispute or automatically delivered central appeal.

## Reuse and validation

Direct reuse of Guard Policy authorize/validate_intent and the warning
ledger correction. Inspected [old Rust bot src/bot.rs:755–894](https://github.com/Lalalalendia/bot/blob/ff30fb6469fb77b7de947791328fae9277bf62f4/src/bot.rs#L755-L894):
manual_override and explicit manual/acting status are useful design
precedents, but public pending user IDs and direct admission override
are not an appeal system. Unconfirmed donor license, no source copied.
No new dependencies.

16 synthetic tests cover nonmember private filing, token/actor/scope,
expiry/rate/replay, current grants, owner fallback, clarification versions,
evidence deletion/dispute, immutable original, shared-derived routing,
new/external restrictions, exact receipt, original-intent cancellation,
irreversible actions, amendment, and warning-ledger correction. Not
tested: real token generation, private UI/delivery, durable storage/rate
CAS/restart, central review, live unban wire flag, real permissions
restoration, protected evidence privacy/deletion, load or production.
