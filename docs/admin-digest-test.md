# F60 · Admin/test statistics over the private TOR socket

The optional Unix command `panda-admin --digest-test-once` processes at most
one statistics edition. It uses no Worker key or Telegram token. This is a
proposed client contract. TOR must implement both routes before deployment.
Alert transitions belong to a separate stream and are not accepted here.

The sample systemd oneshot and timer are disabled until provisioned. Assume
an isolated panda-admin-test user, access to the private test socket, a
root-managed credential file and the binary at the path in the service.
The environment file sets PANDA_TEST_DIGEST_ENABLED to exactly 1,
PANDA_TEST_BOT_ID, PANDA_TEST_CHAT_ID and an absolute PANDA_TEST_TOR_SOCKET.
LoadCredential supplies panda-tor-key under CREDENTIALS_DIRECTORY. Never
place secrets in environment files. The timer checks once a minute after
the previous run finishes. No restart on failure or replay within a run.

## Proposed v1 exchange

Both requests are authenticated JSON POSTs over the dedicated Unix listener.
TOR must bind the credential to Admin/test and verify the configured private
recipient. No user-provided origin, route, target or text. The target object
has profile admin, stage test, kind statistics and numeric bot_id and recipient.

1. /internal/panda/v1/digest/next accepts the target. Respond with the same
   target under target and null slot if idle. Otherwise return target, slot
   and sections. This read must not consume or acknowledge the edition.
2. Slot contains positive schedule, binding, policy and revision IDs, cadence
   (daily, weekly or monthly), Unix seconds start, end, due, expires and
   observed, signed offset in minutes and quiet (null or a two-minute-index
   array). TOR owns calendar boundaries, consent and cutoff. End is exclusive.
3. Sections is an object keyed by approved F25–F46 codes. Each value carries
   exactly the fields in the corresponding reports.rs variant. Use unsigned
   integers or explicit null for unavailable metrics. No free text.
4. /internal/panda/v1/digest/stage receives target, slot and ordered parts.
   TOR must verify the exact snapshot and rendered parts, revalidate eligibility,
   deadline and quiet hours, deduplicate by edition and enqueue atomically.
   Return target, slot, count and status (staged or already_staged). Only
   acknowledge after commit. Never treat this as a Telegram receipt.

Exit 0 confirms staging or an exact duplicate. Exit 2 means empty or deferred.
Exit 1 is unconfirmed. Always start with next on a later tick. No cached
batch replay. See commands.md for the store and delivery requirements.
