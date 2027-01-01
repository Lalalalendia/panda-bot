# GUARD-POLICY-01 — local policy and sanction checks

Package 14: PROMO-GUARD-016 (permissions and audit boundary),
PROMO-GUARD-010 (local lists), PROMO-GUARD-013 (sanctions).
[Requirements](https://app.notion.com/p/44832a84beec8172ada3ef6315ec5fb8).

This offline library is not an API or a database. The authoritative TOR adapter
must authenticate the caller, fetch current policy/delegation revisions, resolve
the exact verified community and target, and provide fresh Telegram rights.
Do not deserialize these structs from commands or callbacks as trusted grants.
All checks must be repeated at durable handoff.

- Access requires a positive user ID, exact profile/environment/community,
  role and explicit capability, live delegation and policy revisions, and
  current Telegram rights. Read-only cannot mutate. A paused guard allows
  configuration but not sanction eligibility. The current model conservatively
  requires a Telegram administrator for privileged operations.
- Local lists have exact typed subjects and checks; no cross-chat inheritance,
  no implicit admin privilege and no global reputation output. A conflict is
  manual, not silently prioritized. A partial, expired, malformed or oversized
  snapshot is unavailable. The 1024-entry limit is a provisional offline bound;
  a production adapter should query a complete bounded subject/check projection.
  Expiry and revocation affect future evaluation, not existing restrictions.
- Sanction intents bind the case, reason, actor, target and observed revision.
  Delete checks the exact author/message/revision and window. Existing external
  or unknown restrictions, protected administrators and stale facts are refused.
  Temporary mute/ban checks reject 30 seconds or less (including safety margin)
  and more than 366 days; repeat the check immediately before dispatch.
  Permanent bans, history removal, kick and restoration remain manual-only,
  even when permitted by the local role. Restoration must match the exact
  local sanction and state; restoring permissions requires an additional
  authoritative snapshot and staging acceptance. No Telegram call is made.
- The result is a pure check, not an execution permit, durable audit record,
  or confirmed sanction. TOR must atomically record state and audit, fence
  the attempt, handle unknown receipts and prevent cross-revision duplication.

## Reuse review

Read [old bot src/bot.rs:596–679](https://github.com/Lalalalendia/bot/blob/ff30fb6469fb77b7de947791328fae9277bf62f4/src/bot.rs#L596-L679)
and [src/store.rs:68–150](https://github.com/Lalalalendia/bot/blob/ff30fb6469fb77b7de947791328fae9277bf62f4/src/store.rs#L68-L150).
The useful design is intent-before-network and no blind retry on uncertainty.
The old restoration uses chat defaults rather than the original individual
permissions; the old store auto-enables unknown chats and changes attempt
settings. None of those behaviours are copied. Source license remains
unconfirmed, so no donor source text is copied. No external dependencies.

Tests cover negative access, scope, role, time, list expiry/conflict/bounds,
target versions, rights, duration boundaries, restoration ownership and
destructive-action restrictions. Database, durable audit, Telegram dispatch,
CAPTCHA and live acceptance are separate work. Package not accepted.
