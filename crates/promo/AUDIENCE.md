# PANDA-PROMO-08 / PROMO-AUD-001–003

Stacked on #25. Offline reports, no live collection or identity tracking.

## Sources and boundaries

- Notion AUD-001/002/003, TRS-484 (native MTProto statistics unavailable
  through Bot API), TRS-485 (pseudonymisation is not anonymisation).
- TOR c31ee2a: recommendations exposure/engine/reach_report.rs and
  feedback/consent.rs: coverage, compatible reach windows, consent epoch
  rotation and erasure. No private code copied or shared identity graph.
- Guard branch #26 at 5d2f7b0: captcha/types.rs, admission.rs,
  policy/sanctions.rs and raid/types.rs. A challenge result is separate
  from an admission receipt; a proposed sanction is not delivery success.
  GUARD-016 canonical ledger is not yet available. No Guard source changes
  or compile dependency. Report adapter schema is provisional.

## AUD-001

Period is explicit half-open UTC; timezone/hour and DST resolution in
TOR. Endpoints are actual snapshots taken at period boundaries, no
interpolated member counts. Snapshot delta and observed membership flow
stay separate, including disagreement. Membership uses canonical episode
IDs, so a rejoin is not a new person. Original messages deduplicate by
chat/message ID, edits by edit revision, album items count as separate
messages. Human activity counts distinct period-local pseudonyms across
the whole period; bot/service/anonymous/channel rows separate. No text.
Retention is continuous episode membership at elapsed 24h/7d/30d
horizons (provisional), with mature known, mature unknown and immature
denominators distinct. A missing fact is not churn. Adapter must prove
continuous coverage per episode, and reconcile actual rights, receiver
gaps, migration and late facts; no full subscriber enumeration.
No numeric value for unavailable coverage; partial observed counts are
not full totals. The report-level privacy gate must authorize every cell.

## AUD-002

Canonical Guard facts only, never raw filters or Telegram updates.
Challenge and sanction counts are cohorts started in requested period,
outcomes as of report observation. Attempts use attempt time; therefore
attempt counts need not equal intents in a period. Confirmed admissions,
unknowns, revoked sanctions, independent admin actions and appeals are
separate. Distinct incident/reason counts do not multiply sanctions.
No inferred prevented damage or false-positive rates. Adapter must bind
current authorized scope and verify stable IDs, episode/attempt mapping,
ledger outcome and privacy coverage. GUARD-016 integration is blocked
until its authoritative contract is available.

## AUD-003

Only approved, mutually opted-in and compatible observations, not the
whole subscriber population. A shared, comparison-specific ephemeral
pseudonym namespace and fixed definition/window are required. The
trusted adapter must verify explicit consent and TG/TOR linkage (no
username/name/IP matching), delete withdrawn subjects and issue one
snapshot watermark for both sides. Local filter removes withdrawn or
unverified comparison subjects from both sets. No returned raw IDs.
Exact distinct sets yield intersection, directional ratios, Jaccard and
observed side-only counts. No forecasts or extrapolation. Partial or
incompatible coverage is unavailable. Conservative complementary
suppression: if any of the three disjoint cells is below approved
minimum, release nothing, including denominators. TOR must implement
transactional history-aware differencing controls, fixed approved
windows, privacy review, bounded retention and revocation. No actual
consent or tracking enabled. No global user graph.

8192 facts per local input is a provisional working budget, not a
product quota. Large reports require server-side aggregation and
appropriate distinct reconciliation, not truncation or summing daily
uniques. No live adapters, storage, scheduled collection or acceptance.

Tests: `cargo test --locked -p panda-promo --test audience --test guard_report --test overlap`.
