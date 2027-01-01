# PANDA-PROMO-02 / F53 — public book-card preview

[Requirement F53](https://app.notion.com/p/44832a84beec810995e2f63fa5a7327f).
Stacked on #11. No runtime, Core, Guard or TOR changes.

## Source audit

- TOR ecd23161c6aa39b74e41c44426ca739a9c73cb39:
  reviewed catalog public predicates, CatalogCardMeta, BookUrl, trusted
  SEO origin, catalogue cards and public cover delivery. Public BASIC
  projection, numeric /books/{id}, published chapter count, and public
  rating 1–5 are the existing contracts. No private source copied.
- Previous Rust bot ff30fb6469fb77b7de947791328fae9277bf62f4:
  src/telegram.rs uses text delivery, not a suitable card renderer.
  No declared license; no verbatim implementation copied.
- Telegram Bot API limits are recorded in F53. Local preview conservatively
  budgets UTF-16 units and 10,000,000 bytes. Title 256 units, input field
  65,536 bytes and JPEG/PNG only are provisional technical choices.

## Adapter contract

- Only current guest-safe public book facts; never a manager's private
  metadata. An eligible book may have zero published chapters.
- Canonical HTTPS link from trusted deployment configuration plus the
  exact numeric route. No external URL fetching, referral or signed URL.
- Generated HTML contains only a bold title and escaped text. The
  adapter must use HTML mode, disable web previews and present one
  "Открыть на TOR" URL button. User-supplied markup is not interpreted.
- Public cover reference requires matching book and revision, verified
  public availability, format, dimensions, byte size and cache bot.
  Adapter must validate actual bytes, avoid unapproved redirects,
  revalidate current publication, resolve opaque references securely,
  convert supported public WebP to validated photo if needed and
  invalidate cache on media revision/rejection. No byte decoder/cache
  implementation or arbitrary URL exists in this module.
- Fresh preview must match the approved payload. A definitive media
  rejection permits a same-content text fallback proposal only; unknown
  or confirmed results do not. Durable attempt, scope/rights, revision
  and once-only delivery fencing belong to Core/TOR.

No staging sends or accepted F53 implementation yet. CORE-009 shared
formatting and real public DTO, scheduling, cache, media retrieval,
delivery and end-to-end acceptance remain open.

## Validation

`cargo test --locked -p panda-promo --test book_card`

17 local regression tests: visibility, freshness, URL, public facts,
escaping, Unicode, limits, media scope, preview changes and fallback.
