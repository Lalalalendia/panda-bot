# PANDA-RUNTIME-01 / CORE-004 / CORE-006 — Admin test delivery once

Explicit Unix-only acceptance entry point: `panda-admin --deliver-test-once`.
Other profiles reject it. No default startup, daemon, schedule, production
activation or automatic retry. `--check` remains network-free; `--live` is refused.

Provisional operator settings (not a deployed config):

| Setting | Meaning |
| --- | --- |
| PANDA_TEST_DELIVERY_ENABLED | Exact value 1, otherwise refuse |
| PANDA_TEST_BOT_ID | Verified isolated Admin test bot ID |
| PANDA_TEST_CHAT_ID | One positive private test chat ID |
| PANDA_TEST_TOR_SOCKET | Absolute path to the dedicated TOR Unix listener |
| PANDA_TEST_WORKER_ORIGIN | HTTPS origin of the isolated Admin test Worker |
| CREDENTIALS_DIRECTORY | Absolute directory of private regular credential files |

The credential directory (e.g. managed by systemd credentials) contains
distinct panda-tor-key and panda-worker-key files. No command-line key,
no production defaults, no direct Telegram or database access. Files
must be private (no group/world permission), bounded and non-symlink.
The operator is responsible for a trusted credential directory and
correct test service provisioning. Do not place real values in the repository.

Before claiming an intent, check exact Admin/test scope and the configured
private chat and verify getMe from the Worker. TOR still grants the only
permitted destination, text and one-time attempt. Worker verifies its
configured bot and test recipient independently. Reuse the same
claim/begin/send/record client without a second transport implementation.

Exit 0 only for a sent receipt durably acknowledged by TOR; 2 for an
empty queue; 3 for a recorded non-sent/uncertain result; 1 for invalid
configuration or an unconfirmed cycle. Status output contains no identifiers,
text or credential values. An unavailable acknowledgement is not proof
of failure; inspect TOR ledger, never blindly replay a send. No automatic
restart on this test exit status. No actual delivery is run by CI.

Tests cover disabled and invalid configuration, separate credentials,
file permissions and bounds, outcome mapping, verified getMe and zero
claim after identity mismatch. Existing mock tests cover the complete
single delivery and uncertainty. Actual TOR PostgreSQL, isolated Worker,
recipient consent and a real end-to-end acceptance remain separate gates.

## PANDA-RUNTIME-01 / PANDA-QUEUE-01 · CORE-008 · F56 intake

On Unix, `panda-admin --poll-test-once` requires exactly
`PANDA_TEST_INBOX_ENABLED=1` and the same isolated bot ID, TOR socket,
Worker origin and credential file layout described above. Delivery and
intake have independent switches. Neither enables the other. Use an
isolated test bot. Telegram polling covers the entire bot inbox, so
PANDA_TEST_CHAT_ID applies only to delivery. Do not share the poller
with another consumer. Ensure TOR inbox routes and scoped credentials
are provisioned before running.

One invocation claims a TOR cursor, verifies Worker identity and absence
of a webhook, polls once (up to 50 updates, Telegram timeout 25 seconds)
and submits the batch, including an empty batch, to the
[private inbox API](tor-inbox-http.md). No webhook deletion or message send.
TOR validates the envelope and the downstream consumer checks the actual
private sender and challenge. Intake alone never binds an account.

Exit 0 means TOR confirmed a nonempty batch with the expected generation
and offset. Exit 2 means a confirmed empty poll. Exit 1 means disabled,
invalid or unconfirmed. On failure check the TOR lease and cursor before
a new invocation. Never force an offset or replay a batch from memory.
A subsequent poll uses TOR's committed offset to acknowledge prior updates
to Telegram. No real account or service is exercised by the mock tests.
