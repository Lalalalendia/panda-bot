# CORE-002 / CORE-008 — private TOR inbox HTTP v1

Proposed wire contract for the Panda client. Server-side implementation
must be reviewed in TOR against its existing ACL and inbox transaction
(PR calex794/tor#2184). This document does not enable a production route.

Transport: private Unix socket, directory ACL controlled by systemd/OS.
Use a separate revocable service credential per profile and environment.
Each request carries Authorization: Bearer <service credential>.
The server resolves the authenticated principal and rejects any mismatch
with bot_id, profile or stage. Never forward the service key to Telegram.
No general-purpose proxy or database connection.

POST /internal/panda/v1/inbox/claim
Request: {"bot_id":1,"profile":"admin","stage":"test"}.
Success: {"bot_id":1,"profile":"admin","stage":"test","generation":1,"offset":8}.
The server atomically reserves the lease in panda_claim_poll.

POST /internal/panda/v1/inbox/commit
Request: the same scope plus generation, offset and updates (array of
Telegram update JSON objects, each with matching update_id).
Success: same cursor response with the committed offset, derived by TOR.
Do not accept a client-computed next offset. Before persistence, the TOR
adapter validates the event type/scope and protects the envelope according
to the data policy. Execute panda_commit_poll transactionally.
Never log the raw request, credential or event payload.
Max 50 updates and 8 MiB payload; HTTP body max 8 MiB + 16 KiB framing.

200 only for committed success; 401/403 rejected principal or scope;
409 stale/disabled/busy lease; 400/413/422 malformed/oversize input;
503 temporary dependency failure or unknown outcome.
No transparent retries. After an uncertain commit, wait for the next
server-side lease and resume only at TOR's committed cursor.
Responses bounded to 4096 bytes; all requests timeout after 5 seconds
at the client. A timeout does not imply server rollback.

No live service, server-side credential storage or event persistence
is introduced by this client implementation.
