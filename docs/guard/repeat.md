# GUARD-REPEAT-01 — bounded local repeat detection

Package 15, PROMO-GUARD-007.
[Requirements](https://app.notion.com/p/44832a84beec819f8f6bcb0bf355751d).

## Logical publications

The trusted inbox adapter supplies exact community, policy revision, canonical
message ID, sender kind, original publication time, current revision and revision
time, complete content coverage and local exemptions. A canonical album counts
once, using a stable representative message ID, album ID and complete aggregate
content; incomplete or conflicting album identity is not counted. The adapter
must classify commands, approved cards, quotes and allowed publications as
excluded. Forwarded, service and bot messages are not evidence of repetition.
Unsupported content or unknown authority invalidates the affected local state.

One retained record per message ID; an edit replaces the old fingerprint and
never creates a second logical publication. Older revisions are stale, equal
revisions with equal retained facts are duplicates. Conflicting identity,
revision or payload resets local history. A missing edit baseline is not
reconstructed. Excluded/short publications keep bounded identity tombstones
without a content fingerprint so edits can remove obsolete matches.

## Comparison

Fingerprint v1: collapse Unicode whitespace only; keep case, punctuation,
joiners and combining marks. Compare exact ordered validated link targets too
(including hidden text-link targets); never extract or visit URLs here.
Minimum length counts non-whitespace Unicode scalar values. No transliteration,
fuzzy matching, full Unicode normalization, semantic model or text storage.

Each community/environment state owns two independent RandomState hash
builders and stores two keyed 64-bit values plus normalized character count.
Keys and fingerprints are process-local, not cryptographic HMACs or anonymous
identifiers. They are never exposed by the result, serialized, logged or
exported across chats. A collision remains possible: a hash match is a
heuristic, not proof of identical text or intent. Full content is borrowed
and the normalization buffer is temporary. Restart or reset loses the keys
and requires warmup. No global memory or automatic sanctions.

An ordered expiry index and fingerprint-to-message index restrict each count
to matching records. Count distinct publications by the same typed actor
within (revision time - window, revision time], with current revision and
original publication timestamps checked. Later observed revisions are not
retroactively applied to older events. Edits do not extend the original
publication lifetime. At least three matching publications are required to
emit one RepeatedContent heuristic. A separate minimum length and threshold
of at least three distinct users yield a local campaign hint only; no
automatic raid verdict, no second individual spam signal. A future adapter
must not use hints from observe-only or disabled modules to escalate another
module. The common decision reducer owns review/observe disposition.

## Resource bounds and failure behavior

Explicit caps: up to 256 communities, 4096 records per community, total
configured product at most 131072 records; input text 16 KiB, at most 16
targets of 2048 bytes each. These are implementation caps, not approved
production defaults. Window at most one day, allowed lateness at most one
window, retention window plus allowed lateness. Records expire on publication
time. Periodic maintenance prunes idle scopes; invalidate on disable,
disconnect or coverage loss, including when no event arrives. Local overflow
resets only that scope, global capacity refuses a new scope. The next complete
window is warmup, with no repeat verdict. A busy chat can exhaust the local
budget (including tombstones); measure capacity and availability before
production. No silent active history eviction.

The authoritative adapter must serialize state access, provide trustworthy
timestamps and policy revisions, and report gaps. Nonduplicate late events
that overlap retained history reset it; ancient events do not count.
The adapter must not pass mixed policy/coverage inputs. Durable effects,
audit, dispatch revalidation, current rights and no blind retry on unknown
result are still TOR responsibilities.

## Actual reuse

Read MIT [privatekey7/telegram-antispam-shield, commit 659b2fbd](https://github.com/privatekey7/telegram-antispam-shield/tree/659b2fbd4e4feaf7415224aa74233d7aa7d4c9f1),
src/history.rs (find_echoes, repeat/campaign tests) and src/text.rs
(fingerprint_with_len). Adapted the length-gated fingerprint and separate
same-sender/cross-sender comparisons, using different normalization, scoped
keys, identity indexing and bounded state. Donor copyright and full MIT
license remain in docs/licenses/telegram-antispam-shield-MIT.txt.
Did not copy the unkeyed DefaultHasher, aggressive punctuation/repeated-letter
folding, join profile classification or FIFO eviction of active history.
No new dependencies.

## Validation

Synthetic tests cover replay, edits, exact normalization and hidden targets,
short/excluded messages, canonical albums, campaign hints, actor/chat/env
isolation, expiry, warmup/restart, policy changes, late events, conflicts,
capacity, keyed scope separation and a reference window sequence. No claim
of cryptographic collision resistance, measured accuracy, load performance,
durable recovery or live TOR/Telegram acceptance. Full Unicode normalization,
adapter parity, representative corpus and production thresholds remain open.
