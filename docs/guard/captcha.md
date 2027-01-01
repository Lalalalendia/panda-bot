# GUARD-CAPTCHA-01 — admission and challenge state

Package 14, partial PROMO-GUARD-001 and PROMO-GUARD-002.
[CAPTCHA](https://app.notion.com/p/44832a84beec81e0a2cfeda72d75f1f4) ·
[Admission](https://app.notion.com/p/44832a84beec812887f2de0b54ea4491).

## Scope

The offline library does not call Telegram or require a TOR account for a
participant. It models three challenge kinds and an immutable per-episode
policy, 1–5 attempts, configurable timeout (implementation cap one day,
no production defaults). A trusted TOR adapter generates the challenge
and CSPRNG 128-bit round handle; it supplies choices, locally renders the
graphic when selected, stores a keyed answer digest bound to the exact
episode/round/choice and implements Verify. No plaintext answer is stored
in this module. The actual factory, digest/key management, graphical
renderer, localization/accessibility, alternate challenge and delivery
adapters are NOT implemented here. All three kinds use the tested common
state machine, not three completed user-facing CAPTCHA generators.

Callback wire format is 37 ASCII bytes: g1:<32 lowercase hex>:<choice>.
It encodes no answer or identity. The authenticated server must resolve
the handle to the exact scope, episode, message and recipient. Each
accepted response records a canonical durable inbox callback ID (not a
lossy hash). A retry consumes no extra attempt, rotates the round handle,
and requires a confirmed new delivery; stale callbacks and stale delivery
receipts cannot apply to the new round. The original deadline is unchanged.

## Admission

Ordinary request requires verified current pending episode, invite rights,
available contact and complete coverage. A temporary contact cannot exceed
300 seconds from the request episode and may be revoked earlier; it is
not the Telegram user ID. No contact or unclear membership is manual,
never evidence of failure. External approval is distinct from a correct
answer, except when an in-flight action has unknown outcome (manual).
An exemption does not grant automatic approval.

Ordinary entry: regular supergroup member and current restrict right
yield a RestrictFirst proposal only; challenge creation requires observed
Panda-owned restriction with exact ID and current group contact. Existing
foreign restrictions, unknown/left state, foreign guard ownership and
inadequate rights do not create a challenge. Administrator is exempt.
No automatic kick, ban or permissions restoration. Successful ordinary
entry verification produces ReviewRestore; safe restoration, overlapping
sanctions and optional first-message/link rules are separate GUARD-003.

Native query fallback: verified current owned request and invite rights
produce a QueueBefore proposal with ten-second deadline; no automatic
approve/decline and no native guard assignment. This is not a real
priority queue or verified end-to-end deadline. The adapter must supply
the original query creation time, not its delayed arrival time. A stale
or conflicting query needs manual reconciliation.

## Persistence and handoff boundary

Created -> Pending -> Retry/Decided -> Acting -> Confirmed/Manual.
Each new value has a monotonic state version. The caller must atomically
compare-and-swap the prior version, write callback identity, consumed
attempt, audit and intent before any external effect. Two parallel
proposals from the same prior state cannot both commit. Terminal and
in-flight states do not permit another handoff. A confirmed answer is
not admission; only a correlated authoritative Telegram receipt may mark
an action confirmed. Failed or unknown receipt requires manual
reconciliation, never blind retry. Actual receipt correlation, idempotency
ledger, serialization and crash-safe CAS are not implemented here.

Before answer or handoff require exact episode, current policy, coverage,
local exclusions, observed fresh rights and contact. Revocation/disable
or policy change stops old automatic proposals; an owned restriction
still needs manual safe resolution. Only a delivered, still-current
challenge can expire into a failure proposal. Lost delivery, expired
temporary contact, missing coverage or unavailable verifier is manual.
No automatic approval after the deadline; handoff of any decided action
has a provisional 30-second validity bound. Approval/decline has no
Telegram generation CAS; production dispatch must revalidate and handle
ambiguous results. No real sanctions or calls in this PR.

## Reuse and tests

Reviewed [old Rust bot src/bot.rs:460–680](https://github.com/Lalalalendia/bot/blob/ff30fb6469fb77b7de947791328fae9277bf62f4/src/bot.rs#L460-L680)
and [store.rs:233–268](https://github.com/Lalalalendia/bot/blob/ff30fb6469fb77b7de947791328fae9277bf62f4/src/store.rs#L233-L268)
plus replay/nonce tests. Adapted the design of opaque generation,
idempotent callback processing and intent-before-network; donor license
unconfirmed, no donor source text copied. Did not inherit one-attempt
default, forced first message, automatic kick or default-permissions
restore. No external dependencies.

17 synthetic tests cover three kinds' common contract, attempt boundaries,
callback size/scope/replay, round rotation, stale delivery, version
conflicts, pass vs external receipt, timeout/contact, delivery and verifier
failure, policy/rights/gaps, external approval, direct entry, generation,
native deadline, exceptions and invalid config. No cryptographic or
graphical generation test, actual durable restart, live Telegram/TOR,
native latency, or production acceptance claimed.
