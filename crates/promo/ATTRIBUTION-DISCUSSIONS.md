# PANDA-PROMO-07 / F51, F54, F55

Stacked on #24. Offline proposals, not tracking activation or a second queue.

## Sources

- TOR c31ee2a2c498ba59c5bd757aa2d77ca70a9953e2: referrals/domain/mod.rs,
  web/auth/referral_alias.rs and referral_capture.rs, referral_book_http.rs,
  organic_discovery_attribution migration and flow_exposure/report.rs.
  Existing reader referral and immutable aliases, 30-day capture, signup
  finalization, and organic/REC exclusive attribution remain unchanged.
  Private TOR code not copied.
- purplesyringa/chronobot 203b553c0c6698e75045b1a5055f0f6af5fb119a,
  src/main.rs. Reviewed native/forward identity distinction; no declared
  license. User session/MTProto, invite hashes and discussion mirroring
  are explicitly not adopted.
- Accepted Notion F51/F54/F55 and their source registry. TOR still owns
  durable facts and authorization.

## F51

Existing own reader referral code/alias display only; no new signup
capture or sponsorship semantics. Current exact own code, resolved alias,
session and public book proof required. Existing /r, /go, /promo and
/books/{id}?ref= remain canonical. Campaign IDs are a separate provisional
pc_ + 26 lower base32 format, nonsecret, never identity or a credential.
TOR must generate unique random IDs, bind exact source/placement/target,
persist immutable association, enforce revocation and unique CAS.
No campaign URL path assumed implemented: issue/resolve proposals return
an allowlisted canonical destination. Only public TOR books/collections
or current verified approved public Telegram usernames, no invite hashes
or redirect parameter. Stale tracking never revokes direct page access.
No deep-link issuance, new referral capture, or live redirect.

## F54

Bounded local validation of canonical event-period facts, not raw user
tracking. Exact campaign scope, current report ACL and policy revision,
approved attribution policy and history-aware privacy release required.
Only verified landing, committed new signup and outbound event adapters
may contribute; no bot/link preview, invalid consent, or nonexclusive
source. Exact duplicate event identity is idempotent, conflicting facts
fail closed. TOR must choose one source globally before the report;
this module cannot establish exclusivity across separate reports.
Partial coverage labelled, unavailable distinct-subject proof or small
cells suppressed. Minimum subject count must be explicitly approved
(up to policy owner; no default). No unique person counts or conversion
rate inferred from period counts. Read/purchase/join metrics unavailable
until canonical adapters accepted. 4096 input events is a working budget,
not a product cap. Durable privacy query history, consent withdrawal,
retention, cross-campaign dedup, coverage and large report aggregation
are adapter work. No data collection activated.

## F55

Logical association separate from native linked discussion. Both channel
and group current explicit proofs, subject permission/publicity and topic
availability are required where applicable. Direct book/team-group can
exist independently without a channel. Native pair must match both
sides; unknown or unilateral native linkage cannot permit independent
crosspost. Automatic forward receipt from exact known source and group
is correlated, never sent again. Independent crosspost requires separate
exact preview, current permissions and a stable channel-message/group
dedup key; prior unknown intent blocks repeats. Logical unlink on
authorized withdrawal affects only TOR relation; no invite rotation,
native link mutation or auto Guard changes. Public links require opt-in
and live exact numeric resolution of approved username. Username syntax
is deliberately conservative; actual Telegram verification authoritative.
Private invitations and full mirroring remain excluded from this package.
No live registration, analytics, posting or discussion operations.
