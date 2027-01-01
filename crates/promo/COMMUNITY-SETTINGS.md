# PANDA-PROMO-01 / PROMO-CHANNEL-002

[Requirements](https://app.notion.com/p/44832a84beec81b5997bd40bbbac2b95).
Stacked on PR #9. Offline proposal logic only; no live dispatch.

## Source audit

- Previous Rust bot [ff30fb6, store.rs](https://github.com/Lalalalendia/bot/blob/ff30fb6469fb77b7de947791328fae9277bf62f4/src/store.rs#L68-L103)
  and lines 133–148: settings scoped by chat. Retain the scoping principle,
  not automatic insertion, default enabled status, or forced attempts.
  No declared license in that revision, no verbatim implementation copied.
- TOR team membership source at a4a2211ce1b462e3629c7c28579b51d891836454
  (translation_team_books/membership.rs; private source).
  Reviewed independent team membership/book authority and transactional
  unlink semantics. No TOR implementation copied to the public repository.

## Contract

- One snapshot per verified environment/bot/chat, with independent desired
  Guard, showcase, autopost and directory flags (all off by default).
  A desired flag is not an effective grant. Directory publication and
  Guard enforcement are outside this module.
- Each proposal carries the exact scope and old/new revision. TOR must
  verify the current account and scope, use transactional compare-and-set,
  record audit and reject races. The module does not persist anything.
- One active association per scope/book, with selection and provenance.
  Public thematic selection grants no editing or official book association.
  Managed links require explicit current TOR book authority, not team
  membership alone. Both require the public guest projection.
- Unlink is scoped and allowed for hidden/unavailable books. It should
  deactivate rather than erase history. No book mutation is proposed.
- Revalidation is advisory and must receive a current active relation
  from TOR; the live dispatch fence must additionally check the selected
  feature, effective permissions, cancellation, and durable queue state.
- Numeric IDs, revision width and evidence timestamps are provisional
  local representations, not a wire contract. Delegation, selection
  changes, migration, activation, real adapters, concurrent SQL tests,
  public DTO, scheduling and audit retention remain unimplemented.
- No arbitrary per-owner chat/book limit is introduced by this module.
  Pagination and resource limits belong to the persistent adapter.

## Validation

`cargo test --locked -p panda-promo --test community_settings`

Nineteen local-policy tests cover scope, revision, independent toggles,
authority, duplicate links, provenance, visibility, revalidation and
unlink. They do not prove actual concurrency or Telegram permissions.
