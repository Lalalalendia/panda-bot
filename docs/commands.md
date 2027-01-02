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
