# PANDA-PROMO-06 / PROMO-BOOK-003–006

Offline proposals, stacked on #21. No runtime, Core, Guard or TOR changes.

## Source audit

- Accepted Notion requirements BOOK-003 through BOOK-006; Bot API 10.5
  poll/entity limits and Bot Developer Terms recorded in the source registry.
- ya7on/leopardybot 583d20ce98239eee8d7d43ed2129fa0ce489c686:
  game/base.rs, game/poll.rs, game/question.rs, router/poll_answer.rs.
  Reviewed question/round identity and native poll receipts; no declared
  license. Do not copy code, CSV ingestion, player tracking or answer logs.
- Reuse local F52 posting fence, F53 card and complete scoped showcase,
  not a second scheduler or organic ranking.

## Native polls and quizzes

Anonymous single-answer rounds, immutable options, 2–12 options and
5–2628000 seconds; conservative UTF-16 budgets. Native regular revoting
is platform behavior, not a local voter ledger. No automatic registration
or translation, no tournament scores. Quiz has exactly one correct option,
fixed question version, optional explanation; max 20 rounds per session is
a provisional bound. User-authored permitted content only. Core/TOR must
authenticate own native receipt, verify native question/options/anonymous
single-answer configuration, map aggregate counts to exact option order,
store a per-round ordered inbox sequence with dedup and handle late events.
Round transitions and session CAS must persist atomically with unique
launch/close/advance intents. Unknown send never automatically repeats;
unknown close can reconcile a confirmed own final aggregate. Strict voter
membership is not guaranteed by native polls. Correct answer only in
trusted launch payload, never callback or public preview. Result visibility,
revote options, nonanonymous voting, question-bank UI, scheduled launch,
session cancellation and durable runtime are not implemented here.

## Week book

Manual editorial selection from current full scoped BASIC showcase.
Slot ID and UTC period resolved by TOR using community timezone/DST.
One logical post identity per chat/week, not per book or revision.
Opt-in for the feature and posting independently. Replacing selection
does not create another post; F52 blocks duplicate keys. Group send rights
allowed only for WeekBook purpose; protected official destinations still
require a channel and TOR admin. No pin, unsolicited DM, automatic rank
boost or auto-selection. Read proposal returns no book if inaccessible.
Recheck fresh F53 and current placement at enqueue and handoff. TOR must
route WeekBook through the weekly policy wrapper, enforce CAS and unique
slot, and maintain selection history. Own-message edit and command handler
are not implemented.

## Spoilers

Private explicit input only; group request is rejected without quoting.
All supplied story text must be covered by native UTF-16 spoiler entities
(no unmasked suffix, malformed scalar boundary or HTML interpretation).
Photo/video only via validated opaque reference and has_spoiler; media
validation/resolution belongs to the adapter. Disable link previews.
No raw Debug, persisted text, automatic deletion or repost. Proposed
publication is reference-only and requires exact explicit draft/target
consent and live permissions, with one-time transactional consumption.
900-second draft age and 64 spans are provisional working bounds.
Public book/chapter label, user copy UI and typed native transport still
open. Masking is client UI, not confidentiality or retroactive hiding.

No live native operations, production activation or staging acceptance.
