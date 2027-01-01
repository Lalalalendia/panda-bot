# PANDA-PROMO-01 / PROMO-CHANNEL-001 — enrollment policy

Scope: offline validation only. The profile remains disabled for live use.
No network, persistence, dispatch, Guard engine, or Core changes.

Requirements: [PROMO-CHANNEL-001](https://app.notion.com/p/44832a84beec8160b9c8df5e2b8b91e2),
[PROMO-CHANNEL-002](https://app.notion.com/p/44832a84beec81b5997bd40bbbac2b95).

## Source audit

Reviewed the previous Rust bot at
[Lalalalendia/bot ff30fb6](https://github.com/Lalalalendia/bot/tree/ff30fb6469fb77b7de947791328fae9277bf62f4),
specifically src/bot.rs lines 211–220 and src/model.rs, src/telegram.rs,
and Cargo.toml. Reused the creator/administrator status predicate as a
typed, local policy; no transport, DB code, or verbatim source blocks
were copied. The source has no declared license at this revision.
The old automatic unknown-chat activation is deliberately not reused.

## Boundary

- Enrollment scope includes environment, bot, and numeric group/channel ID.
  A username, forwarded message, or chat-selection payload is not evidence.
- TOR must independently verify the session, F56 binding, controller
  ownership, explicit confirmation and request consumption. The Telegram
  adapter must independently verify chat type and both memberships.
- The adapter sets evidence expiry from an approved freshness policy, uses
  the oldest check timestamp and treats timeouts/unknown rights as denial.
  Numeric environment/request IDs are provisional local representations,
  not a frozen Core/TOR wire contract.
- The returned candidate is a preview, not authorization. A durable TOR
  transaction must consume the challenge once, enforce unique scope and
  write a disabled enrollment. Before sensitive actions, revalidate live
  rights and desired settings; a previously valid candidate is not enough.
- Module settings, delegation, migration, durable audit and revocation
  are not implemented. No module is enabled by this PR.

## Tests

`cargo test --locked -p panda-promo --test community_policy`

Tests cover role, identity, scope, request and evidence timing, replay
flag, controller conflict, partial capabilities and expiry. Concurrent
consumption, Telegram API failures and actual rights changes require the
real adapters and transactional tests; staging remains mandatory.
