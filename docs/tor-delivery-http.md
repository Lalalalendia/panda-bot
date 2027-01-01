# CORE-002/003 — proposed private delivery HTTP v1

Depends on Panda #4/#6 and TOR #2194 (durable reference-only ledger).
This is a client contract for a future server-side authority. No server
route, account permission, live sender or deployed configuration.

Reuse the private Unix-socket transport and sensitive service bearer from
the inbox client; no public origin, direct database access, redirects,
proxy or automatic retries. Each request carries the same flat scope:
bot_id, profile, stage. TOR must derive scope from its authenticated
principal and check it again transactionally. All IDs are positive signed
64-bit integers except Telegram chat IDs (nonzero signed safe integers).

- POST /internal/panda/v1/delivery/claim: scope only. Response echoes
  scope and lease:null (no eligible job) or lease:{intent,epoch,binding_revision}.
- POST /internal/panda/v1/delivery/begin: scope and exact lease. A 200
  echoes scope and lease with attempt, destination and text. TOR must
  check current source, permissions, binding, consent, expiry and rate
  budget in the same committed transaction as recording handoff. A
  ledger ID alone is NOT permission. No network inside the transaction.
- POST /internal/panda/v1/delivery/record: scope, exact lease, attempt,
  outcome (object). Kinds: sent (message_id), rate_limited (retry_after_s),
  moved (destination), blocked, rejected, unknown. Response echoes exact
  scope, lease, attempt, outcome and recorded:true only after durable
  receipt handling. The migration target must be protected and reconciled
  by the future identity adapter, not automatically used for a resend.

Max request 4096 bytes, claim/receipt response 4096, grant response 32768
(4,096 UTF-16 units, maximum 16,384 UTF-8 bytes before JSON escaping).
Existing 5-second transport timeout applies. 401/403 unauthorized,
409 stale, 400/413/422 invalid, all other non-200 or transport failures
unavailable. Reject malformed or foreign responses; no gateway send
without a valid permit. A lost response after begin may leave a committed
attempt; never call begin again for that lease. A lost acknowledgement
does not justify sending again. TOR reconciles unknown attempts and
controls future lease eligibility. No promise of exactly-once Telegram.

Tests reuse the existing WireMock private-transport fixtures, cover fixed
routes, lease/scope, uncertain begin and receipt, complete 429 delay,
foreign/malformed grants and a mismatched receipt acknowledgement.
