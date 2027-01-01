# GUARD-FLOOD-01 — bounded event-time flood detector

Roadmap package 15, PROMO-GUARD-005.
[Function requirements](https://app.notion.com/p/44832a84beec8152ba83de5111ed6b9e).

## Scope

Offline algorithm only. No global user reputation, storage, network calls,
new dependencies, real thresholds or actions against users. A positive finding
is heuristic RateExceeded; the common reducer decides how to present it,
never authorizes sanctions.

A trusted TOR/inbox adapter must bind the current community, environment,
policy revision, actor kind, local check-specific exceptions, classification,
source event timestamp and processing time. It must report continuity gaps,
revocation and disable transitions even if no eligible message arrives, and
provide stable canonical edit revisions, album IDs and callback action IDs
(not lossy hashes). Topics in the same community share the per-actor policy.
A forwarded publication is a publication, not evidence of malicious intent.
Bot/service/exempt inputs do not increment counts. Unknown or conflicting
facts do not generate a finding.

## Algorithm

- Independent optional publication, edit, command and callback policies; no
  universal default moderation limits. Each policy has short and long windows
  with explicit thresholds. Count distinct events in (event time - window,
  event time]. Exceed means strictly greater than the configured maximum.
- A per-community identity index deduplicates messages and edits separately;
  command and publication cannot reuse a message ID to inflate the count.
  The first accepted member of a canonical album is its single publication;
  subsequent members are deduplicated and bounded. The adapter must keep
  album identity stable. A late earlier member does not retroactively move
  the first accepted publication or create a second result.
- Ordered expiry index and per-actor/category timestamp buckets avoid a scan
  of all community events for each message. Count queries scan timestamp
  buckets in the selected window only; this is bounded, not constant time.
  Expiration removes both the identity and the counted timestamp. Retain
  identities for longest configured window + allowed lateness.
- Accepted out-of-order events are evaluated at their own source time,
  excluding already observed later timestamps. Never retroactively sanction
  a prior event. Delays outside the allowed lateness do not count as flood.
  A nonduplicate late event overlapping retained history resets the local
  state conservatively. New/restarted/reset/reconfigured state warms up for
  the longest window; no findings during that interval.
- Explicit resource budgets: at most 256 communities, 4096 records per
  community, at most 131072 records by configured product, 1–32 retained
  members per album. These are implementation caps, not approved defaults.
  No silent eviction of active history. Per-community overflow resets only
  that state; global community capacity refuses a new one. Periodic
  maintenance prunes idle states. One tracker per Promo process; serialize
  access in the adapter and report overload/coverage gaps.
- Time and revision authority remain external. A backwards processing clock,
  foreign scope, conflicting same-version configuration and stale revision
  are refused. An active policy cannot be restored from an old event alone.

## Reuse review

Read [fmeef/dijkstra_bot at cee1a8f](https://github.com/fmeef/dijkstra_bot/tree/cee1a8f1c13a686c49667808ef1b123e7ed6069c)
and [src/util/string.rs:24–66](https://github.com/fmeef/dijkstra_bot/blob/cee1a8f1c13a686c49667808ef1b123e7ed6069c/src/util/string.rs#L24-L66).
Its Redis/Lua counter and keyed governor limit the bot's outgoing messages,
not a member's distinct incoming activities. Do not copy that mechanism into
Guard or introduce Redis merely to implement local counting. The source
[LICENSE](https://github.com/fmeef/dijkstra_bot/blob/cee1a8f1c13a686c49667808ef1b123e7ed6069c/LICENSE)
is SSPL v1. No source text copied; the implementation is a new bounded
sliding-window detector. Earlier prototype ff30fb64 has no comparable
validated per-actor detector in the reviewed moderation path.

## Validation

Tests exercise independent windows and strict boundaries, identity/replay,
edits/commands/callbacks, albums, multiple chats and actor kinds, delays,
out-of-order event time, disabled/exempt/unknown events, revision conflicts,
coverage gaps, reconnect, restart, local/global capacity, maintenance,
invalid configuration and a reference sequence. CI is required.
No performance benchmark, measured precision/recall, durable state recovery,
live Telegram/TOR integration or sanction execution is claimed.
