# PANDA-PROMO-02 / PROMO-SHOWCASE-001

[Requirement](https://app.notion.com/p/44832a84beec81e5aa7ee6cd5227a2da).
Stacked on #13. Offline read-only selection and paging, no live messages.

## Source audit

- TOR ecd23161c6aa39b74e41c44426ca739a9c73cb39:
  crates/search/src/services/showcases.rs and repositories/showcases.rs.
  Reviewed BASIC guest visibility before LIMIT, latest-added numeric ID
  ordering, release order, duplicate detection and bounded showcase size.
  TOR remains authoritative for scope, facets, release and ranking
  generation. No closed TOR code copied.
- [harababurel/telereads](https://github.com/harababurel/telereads/tree/1a51de8082ac8b5260fc44e5bba98e4bb2b73f61),
  MIT, src/telegram/telegram_bot.rs lines 130–156: inline Goodreads
  lookup and result conversion. No compatible reusable selector or
  permission fence; no code or external Goodreads integration copied.

## Boundaries

- Manual order is preserved for the general Books view. LatestAdded is
  TOR's descending public ID view, not a first-publication event.
  RecentUpdates uses authoritative release order; Popular uses a
  specific period and generation, preserving original rank gaps.
- Apply BASIC visibility, scope, manual membership and exact canonical
  language/genre/tag/fandom filters before local page slicing. Do not
  fall back to a general catalog for empty selection. No hidden titles,
  counts or private reader data are returned.
- Local proof is for an explicitly authorized request or approved owner
  post. A successful Guard check does not imply advertising consent.
  Independent showcase flag must be enabled. Group/private permissions,
  command settings and owner approval must be checked by the adapter.
- Local cap 512 candidates, 24 per page, 64 facet values and 800 bytes
  per facet are provisional working-set bounds, not owner product
  quotas. Incomplete/oversized source fails closed; large automatic
  catalogs require TOR-side filtering and stable keyset pagination.
- The query key binds actor, context, scope, configuration revision,
  immutable query and source generation. Store cursors in server-side
  callback state; same read can replay without side effects. Core owns
  deduplication, opaque callbacks, rate limits and edit/send policy.
  Visibility, book revision and current selection must still be checked
  before F53 rendering and again before handoff.
- No new message, ad, DM, automatic refresh or actual ranking fetch is
  implemented here. TOR integration, F48–F50, F54 and live acceptance
  remain open. No Guard, Core, TOR or dependency changes.

## Validation

`cargo test --locked -p panda-promo --test showcase`

15 local tests covering manual and automatic selection, facets, bounds,
empty results, privacy, revision and cursor fences, source separation
and original ranking order.
