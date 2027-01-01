# GUARD-INTEGRATION-01 — audit and message coordination

Audit of the three parallel development stacks. Fixed snapshots:
- foundation #2: 2cbe334d5a77b482f085a49a03f1a0454f86d9d7
- Core #7: 6d7c2cdf9d333f1959d2fd824c22f50a7c9a9c31
- Promo #31: de4b89e189d64f058750464cebeab04f8cc690b1
- Guard #32: c51413f28bd597c431f6f9feeb852ba1b86fc283

All 13 Guard PRs (#8, #10, #12, #14, #16, #18, #19, #22, #23,
#26, #28, #30, #32) were open draft, individually mergeable into their
immediate bases, with the expected linear ancestry. No main integration.
Relative to foundation, Core had 19 changed paths, Promo 54, Guard 75.
The only overlapping path was the independently added
crates/promo/src/lib.rs. Preserve every Promo export and add guard.
These are tree observations, not proof of integrated runtime behavior.

## Implemented correction

Before this change decide accepted a flat signal slice. No positive signal
could mean a clean observation, missing detector output or a replay.
spam::assess has a completeness flag but it cannot enumerate absent
detectors, and disabling spam bypasses that completeness check.
A valid explicit link rule could therefore produce DeleteCandidate
with another active detector missing.

Use coordinator::coordinate as the message-level integration entry point.
Bind each result to the original observation and current policy revision.
Explicitly account for active flood, repetition, scam, link/word and spam
checks and the applicable newcomer-link window. Stateful replay, warmup,
late, stale, nonrepresentative album and invalid category are incomplete,
not clean. The trusted adapter must supply applicability and exact
detector provenance; Bound is not an authentication mechanism. A disabled
content assessment contradicting an active mode is incomplete. Validate
each signal's source module, observation and rule ID; enforce one bounded
feed. Spam is evaluated at most once against that feed. One reducer key,
one aggregate proposal; no per-detector sanctions. Raid is a separate
community machine: group-level suspicion must not become an individual
message violation. Command/callback-only flood remains a separate path.

Missing active coverage defers an otherwise clean decision and downgrades
DeleteCandidate to Review. This includes missing observe-only coverage
as a conservative v1 integration choice; an actual observe-only positive
finding does not escalate another detector. Positive valid evidence is
retained for review. Off modes remain independent. Existing decide
remains a low-level reducer for tests and composition; neither function
grants execution authority. NoSignal is not a safety certification.
11 synthetic cross-module tests cover actual filter/spam evaluation,
missing checks, stale revisions, duplicate/warmup and late states,
callback/message separation, observe mode, newcomer applicability,
invalid source, capacity, disabled/exempt and unknown actor.

## Blocking interfaces with Core and Promo

| Priority | Observed boundary | Required integration |
| --- | --- | --- |
| P0 | Core delivery::Permit and TorDelivery::begin only carry destination/text | Typed, versioned moderation action permits and method-specific receipts; do not encode arbitrary Bot API methods in a text payload. |
| P0 | Core inbox commits raw updates with Endpoint + update ID; no Guard observation parser/ledger consumer | Decode validated event variants and canonical actor/message/revision/episode; process only committed inbox facts; ensure one decision/action and attempt. |
| P0 | Guard scopes omit bot ID; stateful trackers key by environment/chat | Fence every durable key by Core Endpoint + authoritative binding revision. Explicitly map Promo numeric environment to Core Environment via verified registry, never assume enum ordinal. Instantiate/reset trackers per endpoint/binding; disconnection, replacement and coverage gap invalidate old state. |
| P0 | Promo community settings are proposals, Guard Current is a trusted snapshot | TOR must authorize and atomically persist enrollment, feature flags, role grants and live rights, and enforce freshness at handoff. A preview is not permission. |
| P0 | No durable Guard decision/effect store or transactional scheduling | TOR owns CAS/version, unique events/intents, handoff before network, receipts, TTL jobs and recovery. No blind retry on unknown outcome. |
| P0 | Shared memory requires separately approved privacy/retention and opt-ins | Keep off; actual erasure/backup replay, protected storage and source review must be verified before enabling. |
| P1 | Promo guard_report consumes canonical fact rows, no producer from Guard | Project committed ledger facts only. Separate CAPTCHA answer and admission result, logical intent and attempt, actual confirmed violations and detector hits. Missing evidence is unavailable/partial, never zero or success. |
| P1 | CAPTCHA factory and wire adapters absent; permissions schema not verified against actual API | Implement secure round generation/answer verification and actual rendering; validate exact permission mapping, contact and native query deadline. |
| P1 | Stateful trackers are in-memory; rate/retention limits provisional | Durable replay/coverage reconstruction, measured thresholds, expiry scheduler, bounded load and crash tests. |

Canonical persistence proposal: use Endpoint (profile, environment, bot ID)
and verified binding revision as an outer partition/fence. Separate stable
logical message and decision identity from update replay identity and
effect attempt. A newer observation or policy invalidates pending old
effects; do not resend a confirmed or unknown effect automatically.
A bot replacement must not silently reuse old local ownership.
No mapping or network implementation is added to the other agents' code.

## Requirement coverage (code, not acceptance)

| Package | Functions | Existing local implementation | Still missing |
| --- | --- | --- | --- |
| 14 | 016,010,013 | grants, scoped lists, sanction eligibility | authoritative administration/audit, action outbox and actual results |
| 14 | 001,002,003 | CAPTCHA/admission lifecycle, newcomer/restriction proposals | secure challenge factory, persistence, native timing, safe wire restoration |
| 15 | 004–009 | spam/flood/scam/repeat/links/raid plus message coordinator | runtime parser, state coverage/restart, calibrated false positives, live rights/dispatch |
| 16 | 012,014,015 | local complaints/warnings/appeals and corrections | durable private queue, evidence, notifications, recovery/receipts |
| 16 | 011 | consent gates, central review, event-bound lookup and invalidation proposals | approved privacy/terms, protected persistence, real deletion/backup replay, live use |

16/16 functions have some offline code, 0 packages accepted for production.
Do not mark acceptance checkboxes on local CI alone. Full integration
requires a combined verification tree, then real TOR adapter integration
and end-to-end/negative/restart/load tests. No production or real-user
actions in this PR. No new dependencies.
