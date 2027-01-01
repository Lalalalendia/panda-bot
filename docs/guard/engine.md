# GUARD-ENGINE-01 — offline decision boundary

Roadmap package 15, with inputs from package 14. Covers the common reducer for
PROMO-GUARD-004–009, not completion of any individual detector or sanctions.

- [Package 15](https://app.notion.com/p/44832a84beec8118b46bcb133fdf8884)
- [GUARD-004 common contract](https://app.notion.com/p/44832a84beec814bb709dc7b7a7fac61)
- [Package 14](https://app.notion.com/p/44832a84beec8172ada3ef6315ec5fb8)

## Scope and trust boundary

Panda Promo owns local guard algorithms, TOR owns persistent facts, policy, role,
consent and execution authority. No network calls, database, external dependency,
raw text, real chat or live execution in this change. A trusted adapter must
supply canonical observation and policy revisions, current community membership,
actor classification, exclusions, rights and delete-window status. Filter-specific
exceptions must be applied by the corresponding detector before emitting findings.
The reducer does not authenticate snapshots or calculate the Telegram deadline.
It must not be exposed as an external request handler.

The default mode of every filter is off. An enabled local rule can produce a
single delete proposal only when all checks pass; heuristics, other proposed
automatic sanctions, unknown sender and incomplete coverage require review.
A conflicting active review finding prevents a delete proposal. Observe findings
never grant authority. NoSignal means only that no enabled signal was supplied,
not that the message was proven safe. Unsupported content and albums cannot
produce an automatic proposal. The temporary limit of 64 findings bounds work;
overflow and mismatched observations/policies defer the result.

The decision identity excludes the delivery update ID but includes environment,
profile, chat, message, authoritative content revision and policy revision.
The reducer is deterministic; it does not persist or deduplicate effects across
restarts. The future durable ledger must enforce the logical identity, serialize
edits, reconcile previous actions across policy/revision changes, and recheck
scope, current permissions, policy and exceptions immediately before handoff.
A proposal is not an authorization, sanction, or confirmation of delivery.
An uncertain external result must never trigger a blind repeat. No shared-memory
violation is produced. Link parsing and allow/deny precedence are separate work.

## Reuse review

Reviewed the owner's previous Rust prototype at
[Lalalalendia/bot ff30fb6469fb77b7de947791328fae9277bf62f4](https://github.com/Lalalalendia/bot/tree/ff30fb6469fb77b7de947791328fae9277bf62f4):
- [src/bot.rs:682](https://github.com/Lalalalendia/bot/blob/ff30fb6469fb77b7de947791328fae9277bf62f4/src/bot.rs#L682)
  identifies link entities in text/caption and checks the administrator, but
  immediately calls Telegram. Preserve its separation of entity coverage and
  administrator checks; do not copy direct deletion or implicit activation.
- [src/bot.rs:1295](https://github.com/Lalalalendia/bot/blob/ff30fb6469fb77b7de947791328fae9277bf62f4/src/bot.rs#L1295)
  and [src/bot.rs:1347](https://github.com/Lalalalendia/bot/blob/ff30fb6469fb77b7de947791328fae9277bf62f4/src/bot.rs#L1347)
  cover uncertain deletion and edited captions. Adapt test scenarios to the
  reducer; actual external outcomes remain an integration test.
- [src/model.rs](https://github.com/Lalalalendia/bot/blob/ff30fb6469fb77b7de947791328fae9277bf62f4/src/model.rs)
  lacks the canonical scope and sender-chat distinction required here.

The donor LICENSE file was not found at that revision. No donor source text
or third-party code copied; this is a new bounded reducer using the reviewed
behaviour and existing Panda scope types. Reassess reuse before implementing
individual detectors. No external dependencies added.

## Acceptance

CI must run repository rules, formatting, Clippy, workspace tests and offline
profile checks. The module tests cover all six detector categories, independent
modes, duplicate findings, foreign chat/profile/environment, old revisions,
exempt/unknown/non-user senders, rights, unsupported/edited content and bounds.
Live staging, measured precision/recall, TOR ledger and actual dispatch remain
unverified. Do not mark the package or its six functions accepted.
