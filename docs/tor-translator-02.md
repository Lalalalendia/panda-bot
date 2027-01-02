# PANDA-TOR-02 — translator-side read and preview contracts

Extends the single CORE-009 registry and PANDA-TOR-01 dispatcher. No new
dependencies or runtime activation. All commands are private and require
a bound actor plus an explicit live TOR feature grant. Every answer is
staged with the original authenticated update, exact query, evidence,
binding/policy revision and expiry; the future TOR adapter must recheck
all object and historical recipient rights atomically. No role is granted
by a command name, Telegram sender or local book identifier.

| Feature | Initial Panda-side slice |
| --- | --- |
| F13/F14 | chapter sales, adjustments and own earnings; exact signed integer PC |
| F15 | canonical creator/portfolio metrics, distinct readers vs book-follow relations |
| F16/F17 | actionable text-issue counts, registration review state and protected links |
| F18/F19 | committed release facts vs waiting/blocked/paused/empty; canonical queue preview and low/recovered events |
| F20 | eligible owner book navigation and document metadata preflight |
| F21 | authorized first-page book selector and /book_stats ID 1/7/30/90 |
| F22 | own payout history, pending/rejected/posted; posted is not external settlement |
| F23 | own invitations/applications and team summaries, owner-only pending count |
| F24 | own site-editorial campaign metrics, coverage and unknown values |

The read contract preserves exact UTC source intervals, coverage and
unknowns; queue slots use Moscow time. One displayed PC is 100 existing
minor units, matching TOR pc_amount.rs; no exchange, rounding, share
recalculation, ledger arithmetic or financial action. Current book
commercial permissions and immutable historical earning recipient
permissions are distinct at TOR. No other user's share, buyer, reporter
or operator identity. F21 echoes selected book/period both in query and
in its projection; scope, period, ratings and metrics must be authoritative.
No independent audience calculation, ranking, conversions or CTR.
F24 initial source is site editorial only. Subscriptions, external
campaign attribution, team-level analytics and full selected-book
financial statistics remain unverified source extensions.

Eight translator notice types reuse the existing notice stage for a
specific existing recipient intent. The real adapter must authorize
the exact source, recipient, policy, transition, current book rights,
consent and expiry at handoff; preserve historical financial ownership.
No new fanout, event, or delivery ledger. No temporary release progress
is treated as success, no pending payout as paid, no copied issue or
moderator reason, no hidden roster, no invitation capability.

F20 is metadata preflight only. The original private, non-forwarded
document must be stored in the authenticated inbox, without caption
actions or media album. Name, extension and declared bytes are validated
for TXT, MD, DOCX and ZIP; declared MIME is only a consistency check,
never proof of file content. The upper declared metadata cap is
30,000,000 bytes, provisional, further restricted by TOR/Worker grant.
Explicit owner-selected book and revision are resolved by TOR; the
preflight passes only exact update, selected book, metadata format and
declared size to an atomic preview-only port. File identifier stays in
the inbox. No download, archive expansion, permanent storage, actual
preview job or working chapter is created by Panda code. Future adapter
must enforce actual byte limits, fixed Worker file route, safe parsing,
source hash/fingerprint, cleanup, idempotency, exact current owner,
expiry and numbering validation; final confirmation on TOR only.

No test or production service is enabled. Synthetic tests validate
presentation, selector, current grant, invalid inputs and preflight;
real API, source adapters, paging/mutations and acceptance remain.
