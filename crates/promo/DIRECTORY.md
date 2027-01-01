# PANDA-PROMO-09 / PROMO-DIR-001–002

Stacked on #27. Read-only domain contracts and tests, not public routes.

## Sources

- Accepted DIR-001/DIR-002. Canonical verified registry CHANNEL-001/002,
  AUD-001 snapshot semantics and existing F51/F54/F55 contracts reused.
- TOR f32de21fcbddf0cde0f823dd81e343ce92f3ed6e:
  translation_team_publication/directory.rs and visibility.rs,
  web/auth/public_profile.rs, search/services/catalog_taxonomy.rs and
  repositories/catalog_window.rs. Public-only books/profile/roster,
  canonical taxonomy and visibility before bounded paging. No private
  source copied, no separate taxonomy or public Telegram-link database.
- Source registry TRS-443: SEO family has separate enablement and
  reviewed generations. No sitemap or IndexNow activation here.

## Directory

One stable public TOR ID and slug, exact current registry/controller
and metadata approval, directory opt-in and independently verified
channel/supergroup public username resolving to the same numeric chat.
No requirement to publish TOR books, enable Guard/autopost/showcase or
advertise TOR. Private groups remain usable outside the public directory.
If verification is unknown, stale, revoked, reassigned or inconsistent,
the entry is absent in list/detail/placements. Old slug does not resolve
here. Adapter must establish current registry snapshot, active aliases
and approval of the exact metadata/slug, revalidate periodically and
invalidate all projections atomically when withdrawing approval.
Username verification and external navigation cannot be atomic.

Public card has only approved plain-text fields, canonical taxonomy IDs,
verified public username, public selected book refs/titles, approved
cover ID and optional fresh member snapshot timestamp (not activity).
No internal chat/owner IDs, invite hashes, rights, private media or
hidden book data. Escape plain text in HTML and Telegram adapters.
Taxonomy alias and retirement resolution in TOR. Duplicate canonical
identity is a source error, even if a duplicate row is hidden.
Filter before deterministic public-ID keyset pagination. Complete
bounded batches only, no truncated result mistaken for full catalog.
Large catalogs require TOR-side keyset and same eligibility predicates.
Current generation/cursor state and actual caching are adapter work.

## Placements

Separate explicit reciprocal relation (both sides approved, exact
current subject/community revisions) from community book selection and
contextual recommendations (public taxonomy, current viewer eligibility).
Book transfer invalidates old relation proof; no hidden member inference,
organic rank edits, Guard input or personal graph. Exact relations
first, then count of shared canonical facets, ID tie-break. Contextual
label remains distinct. No recommendations on hidden subject. TOR
must enforce book/profile/team ACL and relation CAS and revoke all
placements on directory opt-out. Reuse existing viewer exclusions.
Transition proof binds current placement, public identity, revisions,
campaign source/target, exact owner and username; resolve via existing
F51 allowlisted destination. Directory/detail/book/team/translator
surfaces supported locally. No new analytics ledger, join inference,
or visitor account requirement. Actual F54 event attribution remains
TOR work. Link preview, SEO and caches must share eligibility gates.

Provisional decisions: /communities/{slug}, lowercase 3–64 slug,
public-ID sort, up to 24/page, 512 candidates per complete local batch,
64 taxonomy IDs per dimension, 100 linked books, 256/4096 scalar
title/description bounds. Not approved product quotas. Freshness policy,
slug routing, display sorting, media and SEO require owner acceptance.
No persistent registry migration, live Telegram checks, TOR handlers,
HTML, cache invalidation, actual tracking or staging. No changes to
Core or Guard. Tests: cargo test --locked -p panda-promo --test directory.
