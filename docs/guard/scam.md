# GUARD-SCAM-01 — local scam and link evidence

Package 15, PROMO-GUARD-006.
[Requirements](https://app.notion.com/p/44832a84beec8164a22adbdf723ff189).

## Scope

This is a local offline detector. No network calls, DNS queries, redirects,
attachment execution, external threat feeds, OCR, ML, profile scraping,
raw message storage or sanctions. The trusted adapter must provide exact
UTF-16-decoded Telegram entity targets and displayed URL labels, provenance,
current typed actor/handle, current policy and scoped exemption. It must not
derive a claimed handle from a mention, display name, quoted text or a fake
from field. Current local incident facts are supplied by TOR only after
review, not learned automatically from a ban or a weak signal.

## Supported address grammar v1

The restricted parser accepts ASCII HTTP(S) addresses with DNS labels.
It normalizes host case, a single trailing DNS dot, scheme case, implicit
default ports and empty path. A host rule matches the exact host regardless
of port, scheme or path, never a substring or subdomain. An exact URL rule
also compares scheme, port and case-sensitive raw path/query/fragment.
Percent escapes must be well formed but are not decoded or rewritten.
Dot-segments including percent-encoded dots are rejected. Userinfo, numeric
IP literals, ambiguous syntax, raw Unicode hostnames and other schemes are
unsupported. ASCII A-labels are compared literally, not IDNA-validated.
This is **not** a browser-equivalent URL parser; unsupported input is partial,
never proof of safety or an explicit rule violation. Production URL/IDNA
coverage needs a vetted version-pinned parser and parity tests. The policy
cannot silently canonicalize a URL into a different page.

Configured allow/official and deny overlap produces a manual conflict.
Display mismatch means the visible address differs from the entity target;
ordinary descriptive labels do not count as URLs. A one-edit ASCII typo
against an explicitly configured official host is a review-only indication;
it is not Unicode UTS #39 skeleton matching, identity proof, or a claim that
the site is unsafe. Raw Unicode URLs remain unsupported without a false
scam verdict. No matching by language, nationality, appearance or general
profile attributes. Legitimate similar domains can be explicitly allowed.

A configured handle is compared only with an authenticated current actor
observation and exact typed Telegram subject. An apparent mismatch can be a
stale official record and requires review. A current reviewed local incident
is also only evidence; expired, revoked or unconfirmed facts do not signal.
Quoted/forwarded warnings do not produce impersonation or display mismatch;
a known denied URL in quoted material yields only a heuristic for review.

## Integration and limits

Up to 32 links per observation, 2048 bytes per URL, 64 link rules and 32
official accounts. Results expose typed indicators and rule IDs, not raw
URLs, names or text. The common reducer still treats ScamIndicator (even a
matched explicit deny rule) as review-only; observe mode observes. Do not
enable automatic deletion for this module until URL semantics, current rights,
durable handoff, quote handling and live acceptance are complete. A partial
assessment downgrades explicit evidence and reports incomplete coverage to
the aggregate feed. The trusted adapter must preserve this completeness
when composing enabled detectors; a missing signal is not proof of safety.
Logical replay identity and single decision are handled by the existing
engine, durable effects and uncertain results remain TOR responsibilities.

## Actual reuse

Adapted account_key validation from MIT [privatekey7/telegram-antispam-shield,
659b2fbd](https://github.com/privatekey7/telegram-antispam-shield/tree/659b2fbd4e4feaf7415224aa74233d7aa7d4c9f1),
[src/links.rs](https://github.com/privatekey7/telegram-antispam-shield/blob/659b2fbd4e4feaf7415224aa74233d7aa7d4c9f1/src/links.rs).
Full license is already retained in docs/licenses/telegram-antispam-shield-MIT.txt.
Removed the donor's global common-account exemptions and accept at most one
leading @. Read src/links.rs and src/banned_links.rs; did not copy URL key
truncation, path lowercasing, dropped ports or learning bans from profile
destinations. Those behaviours do not preserve exact policy semantics.
The [Notion UTS #39 reference](https://app.notion.com/p/44832a84beec815cb68febf88ea457e0)
documents the false-positive caveat; no Unicode skeleton implementation or
accuracy claim is made in this slice. No new external dependency.

## Validation

Tests cover exact rules and ports, path/query case, legitimate domains,
mismatched labels, configured host resemblance, malformed/Unicode/unsupported
addresses, conflicts, quotes, typed actor identities, revoked incidents,
partial input, isolation, replay, resource bounds, and integration with the
spam aggregator. Synthetic offline fixtures, not a measured precision/recall
corpus. Full URL/IDNA parsing, Unicode similarity, raw entity adapter,
durable state, external action receipts and live TOR/Telegram acceptance
are pending.
