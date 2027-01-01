# Reused implementation: Shield24 / Rebuild Bot

Source: [Lalalalendia/bot at ff30fb6469fb77b7de947791328fae9277bf62f4](https://github.com/Lalalalendia/bot/tree/ff30fb6469fb77b7de947791328fae9277bf62f4).
Research: [RES-02](https://app.notion.com/p/44732a84beec818fad11e0bfde69917b).

- src/preflight.rs: copied the two group permission validation functions.
- src/telegram.rs: adapted the existing reqwest client constructor and call path to the
  Panda Worker contract and synchronous Poller interface. Reused the WireMock
  test pattern from src/preflight.rs.
- Cargo dependency versions and checksums originate in the source lockfile;
  the new graph still requires Cargo --locked validation.
- Not reused: direct BotFather URL, automatic retry, truncated retry_after,
  SQLite store, secrets, or old global moderation policy.
- Tests use loopback only. No live service or Telegram credentials.
- Worker endpoint contract: Panda PR #3. TOR persistence: TOR PR #2184.
