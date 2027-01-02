# PANDA-TOR-01 — reader-side projections and notification presentation

Initial offline implementation of the nine existing reader/guest commands
and seven types of existing-recipient notice. No independent business
database, ranking, pricing, fanout, delivery ledger or account permissions.

| Feature | Panda-side slice |
| --- | --- |
| TOR-GUEST-001, F09 | public-only guest search, new books, popularity and public collections |
| F04 | read-only library page, saved archive and unread-update cap |
| F05 | explicitly personalized results and exclusion revision, no public fallback |
| F10 | canonical reader/saved-free/purchase-archive destination |
| F11 | preview of TOR's completed-window aggregate; not a scheduled digest |
| F12 | canonical support navigation and generic committed-reply notification |
| F01/F02/F03 | presentation of first chapter release, first public book activation and committed free opening |
| F06/F07 | minimal reply/mention and direct-mail notices, no copied private text |
| F08 | TOR-authorized volume offer, no calculated price or transaction |

The existing CORE-009 registry is the only menu/command parser. Initial
handler accepts original private human messages from authenticated inbox
updates, with fresh grants scoped to endpoint, actor and update. The
read result must echo the exact context and query with authoritative
evidence and expiry; the final stage receives those values and the
allowed commands. A real TOR adapter must atomically recheck all rights,
binding/policy, resource versions, exclusions, mode and consent before
staging or sending. It must bind the read evidence to the exact response
and use the original update as an idempotency key. A test trait or typed
grant is not authorization. Group public queries require a separate
response-address contract; private commands remain unavailable there.

Read results are limited to six entries, preserving server order and
known/exact/approximate counts. No local pagination cursor, sorting,
eligibility or fake empty result when the source is unavailable. Overflow
links to the site. Links are constructed from configured canonical HTTPS
origin and typed object IDs, never caller URLs, capabilities or paid
storage addresses. Links refer to existing TOR web routes; TOR rechecks
access when opened. Plain text, with link previews disabled by the eventual
transport adapter. Library management, pagination callbacks, age/exclusion
enforcement and canonical destination selection remain TOR work.

Notices only format a pre-existing, exact, bound recipient intent after
current immediate-mode evidence is supplied; the stage attaches the
projection to the same intent. No new business event or fanout. Final
transport handoff and durable receipt stay in CORE-003. The real adapter
must enforce canonical source receipts, first-release facts, exact
edition, recipient eligibility, source dedup, binding revision, marketing
opt-in, block/mute state, expiry, and current notification preferences.
No group, guest ticket capability, body preview, new subscription offer,
price arithmetic, or scheduled delivery. The digest preview does not
mark an event delivered or change the schedule.

Tests use only synthetic authenticated-adapter fixtures. They cover
registry match, guest visibility, canonical links and data validation,
source mismatch, expiry, revocation, every notice type and invalid offers.
The production and test CLI behavior is unchanged; no live adapter,
deployment or actual messages. All affected roadmap functions remain
in progress, not accepted.
