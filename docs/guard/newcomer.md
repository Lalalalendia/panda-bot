# GUARD-NEWCOMER-01 — independent newcomer windows and safe permission proposals

Package 14, partial PROMO-GUARD-003.
[Requirements](https://app.notion.com/p/44832a84beec8167ad0fdc691d32b87c).

## Newcomer windows

All options default off: first message, contextual links, and media restriction.
No silent-reader penalty by default. A confirmed membership episode and actual
ability to write are required, not merely a correct CAPTCHA answer. Start at the
later of confirmed admission and observed start of writable interval. Duration
caps (one day) are provisional; no production defaults. Current policy, verified
scope, continuity and membership must be rechecked. Policy change/disable closes
the old windows; no stale timers that issue sanctions.

The first-message state counts an eligible new user publication (text, caption,
forward, complete canonical album), not edits, service/bot/anonymous/foreign
events. Source time must be in [start, deadline); late processing can still
satisfy that window. Absence can only create ReviewNoMessage with a complete
event-time watermark through the deadline and an uninterrupted writable interval.
Coverage loss or inability to write is Manual, not a violation. No automatic
kick, mute, global spam signal or defined failure penalty. The trusted adapter
provides confirmed admission and coverage, not client claims. State is a pure
versioned proposal requiring durable CAS and audit; restart tests are value-level.

The contextual link window reuses GUARD-FILTERS-01 UTF-16 entity validation and
restricted ASCII HTTP(S) parser. Actual targets of hidden links are checked, not
web previews. The explicit local contextual rule ID and active link_word mode
are required; same engine receives one ProhibitedLink signal. Quoted/forwarded
content is heuristic. Unknown/invalid/unsupported targets defer rather than
assert no links. No action on stale revisions, expired windows or incomplete
coverage. Other detectors stay independent. The existing common reducer is
the only source of a potential deletion proposal; no execution here.

## Permission model

Internal schema v1 has 14 independent bits: send messages (0), audios (1),
documents (2), photos (3), videos (4), video notes (5), voice notes (6), polls (7),
other messages (8), web page previews (9), change info (10), invite users (11),
pin messages (12), manage topics (13). This is a conservative internal model,
not a verified Bot API wire mapping. The adapter must reject missing/unknown
fields or unsupported semantics, not silently coerce them. Effective rights
are the intersection of observed defaults and individual rights in the
supported model. Baseline must be an observed regular member with no
individual restriction. Never overwrite an existing external restriction.

Initial candidate is finite CAPTCHA content-only or newcomer-media-only
restriction. Media excludes polls/previews; disabling previews is not a link
ban. No unrelated settings grants or changes. Initial durations must exceed
30 seconds and be at most one day. The adapter records full baseline, applied
snapshot, exact membership episode, owned lease and current version before
dispatch. Member restore is still manual in GUARD-POLICY-01; this module
calculates a proposed safe restoration for review, not new execution authority.

An owned ledger of at most 32 distinct leases retains exact baseline and
last applied snapshot. Compose by intersecting the baseline with every
remaining restriction. A finite native expiry is the latest remaining
deadline, with earliest deadline returned for reconciliation so a longer
sanction is not removed early. Different deadlines require a reliable
durable scheduler; without it the short restriction can persist too long.
Do not dispatch that plan until scheduling is implemented and tested.
Existing indefinite moderation may be represented; no new indefinite write
is produced. Other expired rows require separate reconciliation.

Release only the selected owned CAPTCHA/newcomer lease, on expiry, disabled
cleanup, or a fresh successful CAPTCHA session bound to the exact owned
lease, member episode and policy. Pass validity of 30 seconds is provisional.
Do not release moderation leases. Recheck current permissions/defaults,
exact ledger version, membership, complete ownership and live restrict rights.
Changed defaults, foreign/unknown restrictions, mismatched snapshots,
stale episode or uncertain observations defer. Remaining finite deadline
of 30 seconds or less (or beyond 366 days) refuses any native rewrite.
If native expiry already restored the observed regular baseline and no
other lease remains, propose no external mutation. No all-true unmute
payload is generated. Telegram has no CAS: revalidation and human conflict
handling still required. Disable stops new restrictions but permits safe
cleanup proposals for owned restrictions, not others.

## Reuse and remaining work

Reuses the existing policy MemberState, CAPTCHA Session, common reducer,
and the existing filter entity/URL validation. Reviewed [old Rust bot
src/bot.rs:560–680](https://github.com/Lalalalendia/bot/blob/ff30fb6469fb77b7de947791328fae9277bf62f4/src/bot.rs#L560-L680)
and [store.rs](https://github.com/Lalalalendia/bot/blob/ff30fb6469fb77b7de947791328fae9277bf62f4/src/store.rs).
Did not copy unconfirmed-license code, forced 600-second first-message
kick or restoring current chat defaults without prior rights.

Synthetic tests cover default-off, membership/write start, event timestamps,
watermark, exclusions, contextual hidden links, mode/expiry, media scope,
unsafe deadlines, layered sanctions, disable, ownership/conflicts, exact
CAPTCHA lease and replay. No new dependencies. Remaining: real TOR
persistence/CAS/lease scheduling, verified Telegram permissions schema,
authoritative inbox and membership adapter, dispatch/receipt handling,
race/403/429/unknown recovery, and live/load acceptance. No real sanctions
or production readiness claimed.
