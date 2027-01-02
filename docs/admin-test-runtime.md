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
