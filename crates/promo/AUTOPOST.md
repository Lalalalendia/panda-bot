# PANDA-PROMO-03 / F52 — posting proposals

[Requirement F52](https://app.notion.com/p/44832a84beec8146a8c4e1d62c026ae8).
Stacked on #15. No production scheduler or sender.

## Source audit

- Panda #4/#7: reviewed crates/core/src/delivery.rs and
  docs/tor-delivery-http.md. CORE-003 already defines single-use TOR
  handoff, attempt fencing, positive message IDs, 429 and unknown receipt.
  Promo must not add another delivery queue. The current permit carries
  plain text only; photo/HTML/button payload needs a coordinated extension.
- [el_monitorro](https://github.com/ayrat555/el_monitorro/tree/a587a838f49f083602d1f3bf2489e13cc2404f82)
  MIT: per-feed template preview and sync job with unique task and no
  retries. Reuse the design principles, not RSS storage or I/O.
- [telefeed](https://github.com/rossnomann/telefeed/tree/3da7d90a8393d899de8b4c938f14f54758b2990f)
  src/feed.rs: title escaping, URL formatting and publication timestamps.
  Arbitrary links and assumed publication timestamps are unsuitable for
  Panda. No copied source or RSS dependency.

## Contract

- A stable key uses scope, canonical source identity, purpose and optional
  explicitly authorized repost ID. Revisions and manual/automatic trigger
  are not part of uniqueness. The trusted adapter must canonicalize
  event-backed manual requests to the same event, never a new draft.
- Use TOR's resolved UTC window and occurrence ID. Expired and pre-enable
  facts cannot create automatic backlog. IANA timezone conversion, DST
  overlap/gap decisions, bounded fair catch-up and slot materialization
  remain TOR work. Manual preview may schedule a future window.
- Three provisional typed layouts, composed of fixed headings and the
  existing escaped F53 card. Combined text/caption budget is checked;
  over-limit requires a new shorter preview. No arbitrary template HTML,
  external URL or custom placeholder engine.
- Exact preview, target, card and revisions must match at confirmation.
  Fresh TOR authority must bind the exact request, verify book/source
  and current controller/bot rights; official posts additionally need
  TOR admin authority. Manual approval is explicit; auto is opt-in.
- Pause is per community and does not change Guard. A separate live
  policy and revision fence at CORE-003 begin must stop pending handoffs.
  In-flight Telegram operations cannot be recalled here.
- Every known ledger state blocks creation of a new intent for the
  same key. Deferred work stays in Core; unknown must be reconciled.
  A repost is a separate manual request after a confirmed original.
  TOR must prove the original key, persist approval, enforce uniqueness,
  perform CAS and record history in one transaction. This pure function
  is not a concurrency or once-only delivery guarantee.
- This module handles book cards only. Collection/rank payloads, real
  first-public facts (F48), edit policy, persistent history and queue
  integration remain open. No live sends or staging acceptance.

## Validation

`cargo test --locked -p panda-promo --test autopost`

19 regression tests cover schedule windows, stale approval, stable identity,
duplicate states, independent pause, rights, repost and safe template limits.
