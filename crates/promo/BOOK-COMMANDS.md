# PANDA-PROMO-05 / PROMO-BOOK-001–002

Stacked on #20. Offline command/reply planning only.

## Sources

- TOR c31ee2a2c498ba59c5bd757aa2d77ca70a9953e2:
  search/domain/mod.rs, repositories/discovery_match.rs, catalog.rs,
  catalog_window.rs and quick_suggestions.rs. The existing title/alias
  relevance, NFKC and Cyrillic normalization, guest visibility and keyset
  SQL stay in TOR. Query maximum 80 scalars matches TOR; do not copy SQL.
- telereads 1a51de8 (MIT), previously reviewed in SHOWCASE.md:
  explicit lookup and result card, no compatible community scope,
  durable callbacks or TOR ranking. No Goodreads or global inline mode.

## Contract

- Explicit commands only; addressed to the authenticated bot, no chat
  surveillance. Bare commands require dispatcher-resolved targeting.
  Per-command opt-in, current community rights and rate reservation must
  be independently verified by the adapter. Public read needs no TOR
  account. The proposed command names are not a frozen UX contract.
- Search uses exact source command and relevance order from TOR.
  Visibility, selector, manual membership and facets before paging.
  New books, chapter updates and popularity remain separate feeds.
  Collections route to a separate guest-safe collection read; its actual
  discovery/list adapter is not implemented by this patch.
- Random selection is uniform on the complete bounded eligible set,
  using injected uniform u64 words with bounded rejection. No top-list
  sample or modulo bias; no fallback to global catalog. Skip previous
  book only when alternatives exist. Empty/singleton consume no entropy.
  Runtime entropy provider and large-catalog source remain open.
- Callback facts are server-owned, bind scope/actor/query/generation,
  exact action and positive known own message. A callback proposes edit
  only; no fallback new send. TOR/Core must atomically consume updates,
  reserve rate budget, persist reply choice and enqueue/edit. The unused
  flag is evidence, not durable consumption. Replayed updates must
  recover the same stored plan, not reroll. Unknown edit is not a new
  message. Rebuild the scoped session and verify exact book/revision
  and F53 guest card before handoff; invalidation means restart, not
  stale rendering.
- Local candidate ceiling inherited from showcase (512), page 24,
  command 512 bytes and entropy rejection ceiling 16 are technical
  bounds, not owner quotas. Larger catalogs need a TOR-side adapter.
  No real handlers, network, queue, database, production calls, or
  integration with the Guard agent. No dependency changes.

Tests: `cargo test --locked -p panda-promo --test book_commands`.
