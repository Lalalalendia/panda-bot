# PANDA-PROMO-04 — F47–F50 source-bound posting proposals

Stacked on #17. No new queue, live bot, production data or dependencies.

## Source audit

TOR main c31ee2a2c498ba59c5bd757aa2d77ca70a9953e2:
- accounts moderation_registration.rs and BOOK-UNIFY migration: approval
  and first chapter release are different facts. A canonical durable
  first-public-book activation fact is not confirmed by this path audit.
  Do not infer it from ID, approval or chapter events.
- social book_collections.rs and web collections/detail_page.rs:
  public collection visibility, owner-only revision mutations,
  at most 100 members and guest filtering. Canonical /collections/{id}.
- search popularity/generation.rs, live.rs, rank_cache.rs and web
  homepage_updates/rank_panel.rs: complete generation (4096 scanned,
  512 retained), three verified readers minimum, score then book ID
  descending, live free/basic hydration, 900-second freshness, four
  public periods. Retained history is not lifetime. No closed code copied.

## Local contracts

F47: all F52 book and digest proposals require current verified channel
kind and post rights, controller permission, and matching protected
official destination classification. Official scope also needs TOR
admin authority; a translator cannot downgrade it into a private scope.
The TOR adapter must derive these facts, not trust client-supplied flags.

F48: the first activation proof binds immutable event ID, book and
actual activation timestamp. The logical key remains the book ID and
destination, not a later revision, owner or chapter event. Unavailable
fact means no announcement; current catalog browsing still works.
TOR must implement/locate canonical facts and transactional uniqueness.

F49: reuse TOR public collections (no duplicate owner workflow).
Filter restricted and out-of-scope books before counting and formatting.
F50: consume a complete retained organic ranking, never calculate it
in Panda. Require fresh generation and current free publication; preserve
original global ranks. Both produce a short text preview of up to five
books, use canonical links, and share F52 approval and ledger fencing.
Five items, header and description truncation, and Unix UTC watermark
display are provisional presentation decisions. The adapter may format
the watermark for readers before final preview in a later revision.
No empty promotional message, no arbitrary URL or collection mutation.

All source evidence is trusted TOR projection, not a public DTO to
serialize as-is. Rebuild exact preview from fresh facts before enqueue
and again before CORE-003 handoff. No actual persistence, source fact
creation, photo delivery, custom templates, channel setup or live
acceptance. CORE-003 typed HTML/link payload still needs coordination.
