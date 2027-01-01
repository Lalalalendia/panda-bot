# GUARD-INGRESS-01 — committed input boundary

Follow-up to GUARD-INTEGRATION-01. Implemented on the pinned combined
verification tree #35 (9e9cb48) because Guard #34 alone does not yet have
Core's Endpoint/Update or the locked JSON dependency. Do not merge this
verification stack in place of coordinated Core/Promo/Guard merges.
Production and other agents' working branches remain untouched.
Reuse Core's serde_json version already present in Cargo.lock; one direct
Promo dependency, no new resolved package or transport dependency.

## Actual execution path (local integration)

Core inbox::Update (already committed and claimed by TOR)
-> ingress::decode(Committed, Binding)
-> canonical Revision and fresh Evaluation snapshots
-> per-Partition Processor::evaluate
-> existing flood, repeat, scam, filters, spam and coordinator
-> Proposal { row, logical key, decision, coverage }.

No live HTTP, Telegram calls, local database or permissions granted here.
Core's existing poller commits raw updates, but does not expose a consumer
claim/read/ack API. TOR must construct these trusted facts from committed
rows and fresh authorization. Committed/Binding flags are interface
preconditions, not authentication or proof of a DB transaction. A polled
Update by itself is insufficient. Real consumer endpoints and persistence
remain P0.

Partition = Core Endpoint (profile/environment/bot ID), exact group ID,
and nonzero authoritative binding revision. Test accepts only independently
configured test chat. Binding and lease snapshots expire and are capped at
60 seconds (technical choice). Stable logical decision key includes the
partition plus message/revision/policy; row ID, claim generation and update
ID identify the consumption attempt separately. Canonical revision and
already-processed/superseded state come from TOR, not edit_date or update ID.
Old leases, foreign binding, expired facts, wrong canonical message/actor
or revision are rejected before updating tracker state.

## Decode

Re-use Core's normalized JSON, with a provisional 256 KiB cap per update.
Top-level update_id must match the committed row, with exactly one event.
Strict numeric IDs and timestamps; group/supergroup only. A sender_chat
takes precedence over Telegram's compatibility from user. Never infer
user rights from payload. Distinguish original/edited text and captions,
forward/quote, command, service, unsupported and album. Known non-link
entities and exact UTF-16 offsets share the existing link parser, including
surrogate/overlap validation. Unknown entity, incomplete content, unsupported
URL, quote/forward or sender uncertainty does not authorize automatic
deletion. Visible and hidden link targets share the same validated spans;
never fetch a URL or guess a host. No Debug for raw input/text or decoded
content. Protected data lifecycle remains TOR's responsibility.

Join request contains subject, source time and reported temporary contact
only, no admission decision. Membership changes distinguish actor from
subject and restricted member from restricted non-member; my_chat_member
must name the configured bot. Do not derive a durable episode or active
permissions from historical status. Service messages do not create another
admission episode. Private/channel/poll events are routed elsewhere;
callback is explicitly deferred to the authoritative private/contact
resolver and no callback_data is trusted. Unknown event is unsupported.
Malformed/oversized update must be durably classified by consumer, not
silently acknowledged or endlessly retried. Unsupported media and
noncanonical album are deliberately partial; full album grouping and
media activity classification remain open, can reduce flood coverage.

## State and effect boundary

Processor is isolated per exact binding. It validates policy/current
authority snapshots before calling detectors, constructs message activity
from decoded provenance, and invokes existing stateful and content logic.
Required but absent newcomer-window result is incomplete. Explicit
scope-specific list results, authorized publication and verified current
handle are supplied by TOR; no blanket exemptions from the payload.
Disabled policy/gap resets trackers. Call invalidate after lost lease,
uncertain/failed commit, pause or disconnect. A new binding requires a new
Processor. On restart a fresh tracker warms up before it can establish
complete rate/history coverage. This is not durable recovery; actor
history rebuild, per-binding/global memory budgets and scheduling need
authoritative runtime implementation. Don't retain a processor per
arbitrary chat from raw events.

TOR must transactionally check binding/claim/current observation/policy
and expected version, persist one decision and its typed action intent,
then acknowledge consumption; already committed replay reads stored
decision instead of running stateful detectors again. Separate action
attempt/handoff and actual receipt, including unknown outcomes. No
automatic action is dispatched by this slice; DeleteCandidate is only a
proposal. Shared memory stays off. Admission/CAPTCHA, newcomer windows,
private callback resolver and raid transitions are not wired to durable
events here.

13 synthetic JSON-to-domain tests cover exact UTF-16 hidden target,
bad entities/size, bot/binding/test fences, replay/edit, forward/anonymous
sender, separate routes, join and membership distinction, malformed
input, stale claim and actual flood/repeat/spam/scam/filter composition.
They do not prove actual TOR claim semantics, end-to-end live dispatch,
restart persistence, privacy or production readiness.
