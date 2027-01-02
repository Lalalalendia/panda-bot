# CORE-009 / TOR-GUEST-001 — static command/menu boundary

First slice of PANDA-RUNTIME-01 / PANDA-TOR-01. Same profile-owned registry
for menu and command resolution. Group context permits only explicitly
public TOR entries. Private Admin, translator and community commands
require an affirmative current authority check, including direct calls.
The function returns an invocation, never an executed business action.
No claims about availability of any registry entry: the production caller
must query TOR for current feature flags, actor, scope and object rights.

The guest menu covers search, new, popular, collections and support.
Deep-link binding is explicitly excluded from the plain start/help route.
Optional bot mention is exact (ASCII case-insensitive); foreign commands,
controls, overlong Unicode arguments and unexpected arguments fail closed.
Message output uses plain text, no parse_mode; UTF-16 bounds are shared
with the delivery contract. No untrusted data rendered as HTML.

Acceptance for this slice: profile/feature ownership, menu and direct
dispatch equivalence, private/group and access matrix, revocation after
menu display, foreign mention, Unicode and literal text. No external
dependencies. Remaining: real TOR authority/DTOs, callbacks, pagination,
safe links, full command coverage, runtime and live UX. No production
activation, no new privileges and no endpoint for admin mutations.

## PANDA-ADMIN-01 · F25–F46 · private summaries

The Admin binary checks registry coverage at startup. The Admin library
accepts one authenticated inbox update via `panda_admin::handle`. Bind
the endpoint and bot name from trusted configuration. The caller must
verify inbox provenance before parsing. Never use raw webhook input.
Only original private human messages are supported. The provisional
maximum command age is five minutes. Pass a trusted Unix clock.

| Command | Feature | Summary |
| --- | --- | --- |
| /moderation | F25 | Модерация |
| /reports | F26 | Жалобы |
| /support | F27 | Обращения |
| /turnover | F28 | Оборот и комиссии |
| /payouts | F29 | Заявки на выплаты |
| /registrations | F30 | Регистрации |
| /activity | F31 | Активность |
| /overdue | F32 | Просроченные обращения |
| /anomalies | F33 | Аномалии |
| /security | F34 | Безопасность |
| /bans | F35 | Fail2ban |
| /vps | F36 | Состояние VPS |
| /github | F37 | GitHub |
| /ci | F38 | CI/CD |
| /deployments | F39 | Развёртывания |
| /backups | F40 | Резервные копии |
| /errors | F41 | Ошибки сайта |
| /latency | F42 | Время ответа |
| /seo | F43 | SEO |
| /queues | F44 | Фоновые задачи |
| /dependencies | F45 | Зависимости и уязвимости |
| /certificates | F46 | Сроки сертификатов |

TOR owns the exact allowed feature set. Grant access per request, including
menu refresh. Read the matching numeric report with the same endpoint,
actor, update ID, binding revision and policy revision. TOR must aggregate
only permitted categories, including partial F32 and F33 access. Omit
unauthorized or missing values (None), never fill them with zeros. PC
figures use whole PC only. The adapter must reject unrepresentable
amounts. Window zero denotes a point-in-time snapshot.

The stage adapter must recheck the complete context, current rights,
consent, data freshness and deadline atomically. Deduplicate by scoped
update ID. Recheck at delivery. No arbitrary text fields, no sender or
direct business actions here. The production TOR adapter, live routing
and notification subscriptions are still pending. No new HTTP routes,
credentials or dependencies. The fixtures are local only.

## PANDA-ADMIN-01 · F32–F36, F38–F46 · alert evaluation

The Admin library evaluates 36 numeric signals from typed reports. TOR
supplies consent, fresh access, policy and current checkpoint. Partition
by complete stream including environment, recipient, revisions, signal,
source subscription and window. A changed policy requires a new revision
and a fresh stream. Never reuse a previous user's checkpoint.

Thresholds are inclusive. Configure clear < warning < critical, reversed
for certificate days remaining. A missing measurement advances ordering
without changing incident status. Repeats are counted, escalation is
immediate and stays latched until a measured recovery. Warnings use the
authorized immediate or digest route. TOR must supersede pending digest
items after escalation or recovery and recheck permissions before delivery.

Commit the checkpoint and optional intent in one TOR transaction, comparing
the prior sequence and revalidating all grants and deadlines. On lost
response reload authoritative state before replay. Never infer delivery
from a checkpoint. Only a test store exists here. No autonomous polling,
live TOR store, digest scheduler or Telegram sends are enabled by this PR.

## PANDA-ADMIN-01 / F60 · scheduled digest processing

Call `digest::tick` with a trusted clock and a TOR-issued calendar edition.
TOR supplies the exact UTC period boundaries and due instant for the
recipient's local day, week or month. The period is half-open. Do not
derive a calendar month by adding 30 days or use the host timezone.
A grant must expire before the next timezone offset transition. Reissue
the same edition after a clock change, preserving its deduplication key.
Quiet intervals include their start and exclude their end. Use None for
no quiet hours. A deferred tick does not consume the edition.

The store must return only granted, current period aggregates and at most
one pending transition per stream, with its current checkpoint. TOR must
supply the same policy revision throughout the batch. Close or escalate
before dispatch to suppress obsolete warnings. Only a previously surfaced
warning qualifies for a recovery digest. Critical incidents stay on the
immediate path. Empty editions do not enqueue messages.

Provisional batch bound: one section per Admin feature and at most 128
pending streams. Reject excess input, never silently drop it. Keep whole
blocks in order within Telegram's UTF-16 limit. The store must atomically
compare the batch revision, verify rights and quiet hours, deduplicate
by edition and insert all parts with stable indexes. On lost response
reload the edition. Revalidate each part before delivery, including the
current incident state. No production scheduler, TOR store or transport
is activated by the library. Tests use an in-memory adapter.
