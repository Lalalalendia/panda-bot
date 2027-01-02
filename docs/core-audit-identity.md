# PANDA-RUNTIME-01 / PANDA-IDENTITY-01

## CORE-007 — operational log and retention boundary

The existing isolated Admin/test one-shot poll and delivery entrypoints
now emit closed-schema JSON operational records to stderr. The existing
stdout summaries and exit codes are unchanged. Only version, UTC seconds,
profile, environment, event kind and retention class are accepted.
No user, destination, operation IDs, arbitrary diagnostic strings, raw
payloads, credentials or message/file content. A failed log write must
not trigger another network handoff or alter the durable outcome.
The write interface returns I/O errors; the isolated one-shot runtime
does not retry or report a delivery failure solely for an audit write.
Local logging is not a substitute for TOR's committed business audit.

The canonical retention policy implements the agreed minimum intervals:
30 days for successful delivery and technical logs; 90 for errors;
365 for administrative audit and incidents. Preserve post history and
anonymous aggregates; no automatic deletion of raw membership evidence
until its policy is agreed. No early deletion override in this slice.
A single sweep reads at most 64 candidate references, verifies endpoint,
duplicate IDs, expiry and terminal state, and requires a durable replay
fence and preservation of aggregates. Active and unknown attempts are
protected, even if aged. The actual TOR adapter must recheck the complete
candidate, current policy and references atomically in the database
transaction; a stale selection is not authorization. Metrics distinguish
removed, changed, protected, eligible lag and full batches. Failures
require a fresh canonical scan; earlier committed deletions are not
rolled back. No live cleanup or database access in Panda. Durable
tombstone TTL, local log rotation/disk budget, restore/privacy policy,
real index/locking and cleanup runner remain to be implemented/accepted.

## F57 — linked login status

The shared command registry exposes only the explicit private bound
/login entry for Panda TOR, subject to the same fresh server grant and
query/response/stage checks as other private reads. Disabled, enabled
with identity revision, and unavailable are separate authoritative
states. The response links only to the already existing canonical
/login screen, without state, session credential, URL parameters or
automatic account linking. It does not initiate a login, create an
account or issue a session.

TOR must implement and accept OIDC Authorization Code + PKCE S256,
configured issuer/audience/JWKS/signature/expiry validation and browser
state/nonce binding using a vetted server client, verified stable
issuer+subject association with the existing F56 link, explicit opt-in,
atomic session/audit, role checks and revocation. No account lookup by
name/email/phone. Provider compatibility and real redirect setup remain
unverified. Do not treat the bot-side status as OIDC implementation.

## F58 — committed security notices

Typed login (method and coarse device), aggregate risk, password change,
link change and revoked-session events reuse the existing Panda TOR
notice preparation and exact authorized recipient intent. Event time
must be nonzero, not future, and not later than the source observation.
Risk is explicitly not proof of compromise. Minimal text and canonical
/me/security/sessions link only. No raw address, identity, code, session
identifier or secret link. No action from notification. Actual TOR
event producer, rate limiting, consent, profile selection, incident
deduplication and final live handoff remain required. First adapter is
Panda TOR only; other profiles must be wired with exact scope.

## F59 — decision evidence only

Provisional isolated test grammar: /confirm_action <canonical 43-char
code> and /reject_action <same code>. Separate from menu and normal
command parsing. The code is transferred explicitly from TOR to the
private original human Telegram message. No forwarding, group, foreign
mention, business sender, document or arbitrary action. The existing
authenticated inbox is the only source; the core adapter passes only
endpoint, actor, update ID, event time and decision. The code is not
returned, echoed, logged or sent as a separate argument. The TOR grant
must verify the original persisted event and secret, binding, exact
browser session, operation, resource/revision, canonical intent digest,
policy, expiry and rate limit. The provisional lifetime ceiling is 300s.
The final record port rechecks all those fields atomically and returns
the exact fence plus recorded/already-recorded status. Lost or malformed
receipt requires reconciliation against the durable audit, not a blind
retry. Neither approval nor rejection executes the underlying operation
or establishes a session. The site still requires current password
proof, fresh role/object rights and atomic one-use consumption of the
unchanged intent. Recovery, explicit enabled operation policies,
source verification and production acceptance are unresolved.

## Verification

Synthetic tests cover exact 30/90/365 boundaries, protected rows and
aggregates, mixed scopes and duplicates, concurrent candidate change,
write failure, private linked status, minimal security alert consent,
separate decisions, invalid private message shape, stale grants and
receipt mismatch. No new dependencies, no enabled live service, and
no real messages, credentials, migrations or VPS changes. The four
roadmap functions have partial implementations, not acceptance.
