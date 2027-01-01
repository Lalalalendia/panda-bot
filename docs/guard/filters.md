# GUARD-FILTERS-01 — local word and link filters

Package 15, PROMO-GUARD-008.
[Requirements](https://app.notion.com/p/44832a84beec81a3aebde34009f5ba33).

## Rules and precedence

Compile immutable rules once per authoritative community/policy revision.
Host means exact DNS host; domain means apex and descendants; subdomains means
descendants only; exact URL compares scheme, host, port and raw path/query/fragment.
Reuse Guard Scam's restricted ASCII HTTP(S) parser. No second URL parser or
network requests. Raw Unicode, unvalidated punycode, bare domains, other
schemes, invalid escapes and ambiguous paths are unsupported. Full IDNA and
browser-parser parity remain required for production.

A permitted exception must explicitly name a deny ID and prove narrower
scope at compilation. A URL may exempt one page from a domain rule, a host
from a domain tree, or a longer literal phrase from a word rule using the same
mode. Equal scope, missing deny, or unrelated exceptions fail compilation.
No implicit allow-by-specificity or global bypass. Other independent denies
still apply. Unmatched content is neutral. There is no default global deny.
An exception is not evidence that an address is safe. Rule changes require
a current Configure grant; prepare_update only prepares a candidate for
preview, not activation. TOR must validate the authoritative revision,
persist the immutable candidate and audit atomically, and retain the prior
valid revision on failure. No chat command or web UI in this slice.

Word modes: exact case-sensitive whole word/phrase, exact literal substring,
and lowercased whole word/phrase (review only). Conservative boundaries accept
whitespace and known punctuation, not arbitrary Unicode marks; this is not
Unicode word segmentation. A word exception covers only the specific occurrence
inside its longer phrase. Overlapping matches count; an unrelated occurrence
cannot be suppressed. No regex, arbitrary scripts, transliteration or
language-based rules. Regex remains optional pending actual need and bounded
compilation/runtime tests.

## Entity handling and evidence

A single UTF-16 to UTF-8 scalar-boundary map validates all entity offsets,
including supplementary-plane characters. For URL entities slice the visible
text; for text_link use actual target, not label. Invalid ranges, surrogate
splits, overlapping link entities or unsupported entity types defer the whole
assessment. Formatting/non-link entities may overlap links. Caller must
classify non-link entities explicitly and supply current caption/text, exact
revision, provenance, coverage and exemptions from a trusted inbox adapter.
No guessed links or content from unknown messages; unsupported formats never
imply safety. Native forwards and quoted content are review-only. A malformed
or unsupported address or match-overflow downgrades all findings to heuristic
and marks coverage partial.

Exact matched denies can yield explicit rule evidence under complete,
original, verified context. The existing reducer can only propose deletion
when automatic mode, current rights and message window permit; this is not
execution authority. Folded words, quoted material and partial assessments
are heuristic. Other detector findings must be merged once; the future
adapter must propagate completeness, revalidate revisions and rights, and
handle durable action receipts without blind retry. Per-check exemption
does not bypass flood, scam or other filters. Newcomer rules remain separate.

## Bounds and reuse

At most 48 rules, 128 bytes per word pattern, 16 KiB text, 128 entities,
32 links, shared 2048-byte URL cap, 256 overlapping hits per word rule.
Folded text bounded to 32 KiB. No dependencies added. Matching work bounded
by rule count, input length and literal length; not a benchmarked guarantee.
Results contain reason/rule IDs only. Raw content is borrowed, not retained.

Reviewed [old Rust bot src/bot.rs:682](https://github.com/Lalalalendia/bot/blob/ff30fb6469fb77b7de947791328fae9277bf62f4/src/bot.rs#L682):
text/caption entity coverage and edited message routing are useful, but the
old boolean deletes all links immediately; no donor source text copied.
Reuse existing Panda scam/address.rs parser and Guard policy authorize and
common reducer directly. [Regex research](https://app.notion.com/p/44832a84beec81f68e84c6c2f7ba57d4)
is a candidate only, not a dependency decision.

Synthetic tests: domain boundaries, explicit exceptions, case/port/query,
UTF-16, hidden links, malformed entities and URLs, word boundaries and
overlapping matches, quotes, caption/edit/replay, permissions, isolation,
limits and independent detector findings. Production IDNA/parsing, full
Unicode segmentation, Telegram/TOR integration, real policies, load and
live acceptance remain pending.
