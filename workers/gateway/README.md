# BOT-02 · CORE-001

One module Worker per profile and environment. Entry point is index.mjs.
No route is deployed by this change. Use distinct bindings in each instance:

- PROFILE is tor, admin or promo. STAGE is test or production.
- BOT_ID is the expected decimal bot ID. TEST_CHAT is the single permitted
  outbound chat ID in test. Use a separate test bot and nonproduction data.
- BOT_TOKEN and GATEWAY_KEY are Worker secrets. Use separate random
  32–128 character base64url keys for every deployment. Keep credentials
  and request bodies out of logs, traces and configuration files.

POST /v1/{stage}/{profile}/{method} requires Bearer authentication.
For sendMessage, also pass X-Panda-Bot with the expected decimal BOT_ID.
A missing or mismatched ID is rejected before contacting Telegram. This
header stays inside the Worker. Upgrade callers before enabling this route.
Send JSON with numeric chat IDs. The method allowlists live in policy.mjs.
The calling service must check getMe and getWebhookInfo before polling,
check the actor, chat, eligibility and environment for every update, and
commit the inbox before advancing offset. The webhook check only returns
a configured boolean. The gateway does not establish user permissions.

TOR download accepts only file_id and resolves the path through getFile.
Consume the entire binary stream, compare X-Panda-Size and quarantine any
partial or unvalidated file. Promo sendPhoto accepts an existing file ID
or raw image/jpeg with Content-Length and X-Panda-Chat. The Worker builds
its own multipart body. Maximum file size is 20 MiB.

A failed handoff, timeout, invalid response or interrupted request may
still have applied the action. Record an unknown outcome and reconcile it.
Never retry on HTTP status alone. For a confirmed Telegram error honor its
numeric error_code, retry_after and migrate_to_chat_id. Recheck permissions
before a new attempt. A migrated chat needs a fresh binding check.

Run node --test tests/gateway.test.mjs on Node 22+. These tests use injected
fetch and the Node timing-safe comparator. Deployment, Cloudflare runtime
compatibility, limits, rate control and live acceptance are separate checks.
