# PANDA-PROMO-INTEGRATION-01

## Snapshot and boundary audit

Isolated draft #33. Preserve actual commits, not copied/reimplemented modules:

- Promo #31 de4b89e, stack #9, #11, #13, #15, #17, #20, #21, #24, #25,
  #27, #29, #31: 27 requirements have local implementations.
- Core #7 6d7c2cd (includes #2/#4/#6).
- Guard #32 c51413f (in progress; final ledger not yet available).
- Worker #3 59a60bf. Only Promo lib module declarations conflicted.

Original branches unchanged; no main merge. Snapshots must be refreshed
and checked again before an eventual release. This is a boundary audit,
not complete security or acceptance review of every feature.

## Confirmed integration gap: poll events

Anonymous poll aggregate updates are delivered as poll, not poll_answer.
Before this change Rust WorkerPoller, Worker policy, and TOR inbox
validated_event all omitted poll. This would lose aggregate results.
Panda now requests and admits poll for Promo only. TOR #2206 proposes
the matching allowlist change and extends its real Unix socket / PG
acceptance fixture. No change to other profiles. Inbox encryption and
scope checks remain in place. A later authorized consumer must match
current native poll receipt, exact scope and options, handle revisions,
and never retain an individual voter ledger for anonymous modes.
No consumer or poll launch is enabled here.

## Remaining integration dependencies

| Boundary | Current state | Next accepted work |
|---|---|---|
| Inbox | Scoped private claim/commit, raw updates; poll fix | Durable consumer, verified event normalization, dedup and revision |
| Identity | Core endpoint profile/stage/bot; Promo numeric environment; Guard profile/stage | Explicit trusted mapping, current binding and bot identity checks; no guessed environment IDs |
| Communities | Local verified enrollment and settings | TOR-owned registry, owner/delegation CAS, read and mutation API |
| Delivery | F52 proposals; Core #7 text-only permit and receipt | TOR producer / handoff revalidation; shared typed operation contract |
| Cards | F53 HTML, optional photo and canonical link | Typed HTML/photo/buttons; no silent text fallback |
| Commands | Local parser, callbacks and read proposals | Authorized consumer and exact reply/edit payload |
| Polls | Local lifecycle and native aggregate validation | Typed send/stop, durable receipt-to-round mapping and consumer |
| Analytics | Local aggregate projections, privacy gates | Canonical ledger, retention and explicit privacy authorization |
| Directory/partners | Local public projections and consent | TOR pages, registry, approval CAS, live checks |
| Guard | Separate in-progress modules | Final GUARD-016 ledger adapter; do not infer sanctions from signals |

Existing Core Sender must not be bypassed. A domain proposal cannot
manufacture a delivery permit or authorize external Telegram operations.
Core currently has only the polling Worker client, not a live typed send
adapter. The shared delivery contract and runtime are coordinated with
agent 1; Guard remains agent 2's responsibility. No new queue, shared
secrets, live permissions or production flags. Integration CI is not
live staging acceptance. All 27 Promo requirements remain in progress.
