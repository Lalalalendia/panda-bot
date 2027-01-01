# GUARD-SPAM-01 — explainable local spam aggregation

Package 15, PROMO-GUARD-004.
[Requirements](https://app.notion.com/p/44832a84beec814bb709dc7b7a7fac61).

## Behaviour and boundaries

Compile per-community phrase rules once per authoritative policy revision.
No hard-coded production phrase list or threshold, language allowlist, profile
classification, external scanner or new dependency. A bounded lowercase word
sequence finds whole multiword phrases; punctuation splits words. It is not
NFKC, full Unicode segmentation or fuzzy matching. Text, captions and edits
use the same borrowed interface. The adapter supplies the verified number of
link entities, including hidden targets; this module does not parse URLs,
visit links or infer safety from a missing entity. Unsupported content and
unknown provenance are unavailable, not safe. Quoted/forwarded content is
not attributed as original solicitation; verified external findings can
still be considered.

Combine three families of evidence: content (configured phrase, scam or
word rule), presentation (link density, narrow hidden splitter, link rule),
and activity (flood, repeat, raid). Correlated signals within one family
do not increase the family count. Requiring two or three families is a
provisional conservative design, not a statistically calibrated model.
Observe-only or disabled external detectors never escalate another filter.
Spam itself emits at most one heuristic SpamPattern. In automatic mode
this is still review, never an irreversible action. Explicit link/word
rules remain the existing engine's separate responsibility. No new penalty
for spam score. An exemption for spam leaves other enabled checks intact.

Assess validates exact observation and policy revisions, current authority,
complete enabled-detector feed and bounded input, then calls the common
reducer once for the resulting combined decision (the initial call validates
and evaluates the original feed without any side effects). Missing data or
over-capacity does not create an automatic proposal; with spam in review or
automatic mode it downgrades an otherwise automatic delete proposal to review.
Observe-only spam cannot veto other explicitly approved actions. NoSignal
does not mean proof of safety. All input is trusted adapter data; this is not
an externally accessible handler. No text is retained in the assessment;
it exposes typed indicators and rule IDs only.

Bounds: text 16 KiB, normalized text less than 32 KiB before the trailing
separator, up to 32 phrases of 128 bytes, 128 link entities, and the engine's
64-signal total. Only an authoritative adapter may supply coverage and
per-check exemption; durable replay, effect deduplication, rights refresh,
audit and privacy retention remain TOR responsibilities.

## Actual source reuse

- MIT: [privatekey7/telegram-antispam-shield, commit 659b2fbd](https://github.com/privatekey7/telegram-antispam-shield/tree/659b2fbd4e4feaf7415224aa74233d7aa7d4c9f1).
  Copied the body of [src/text.rs hides_characters_in_words](https://github.com/privatekey7/telegram-antispam-shield/blob/659b2fbd4e4feaf7415224aa74233d7aa7d4c9f1/src/text.rs#L96-L110)
  into obfuscation.rs, with attribution and the full donor LICENSE under
  docs/licenses/telegram-antispam-shield-MIT.txt. The splitter predicate is
  intentionally narrower (no joiners, direction marks or language/script
  classification). Even a narrow splitter can have legitimate uses; it is
  one weak presentation indicator. Do not copy the donor's direct verdicts,
  profile/script bans, model or unkeyed fingerprints. Read src/heuristics.rs
  and src/moderation.rs for the original rule/ML combination.
- Apache-2.0 metadata: [akey098/rspamd-telegram-bot, e3327cef](https://github.com/akey098/rspamd-telegram-bot/tree/e3327cef21020fdc7a44cd49c729d7fc5980ca1d).
  Read src/handlers/scan_msg.rs and the disabled modular heuristics.lua.
  The scanner builds email headers containing user/chat identifiers, sends
  message text to Rspamd and uses Redis-based trust. No code copied, no new
  network dependencies. Neither source's advertised accuracy was verified.

## Validation

Synthetic tests cover multilingual book messages, combined indicators,
scope, revisions and deterministic replay, incomplete feeds, quotes, bot and
unknown sender, disabled/observe-only detectors, local exclusions, rule
boundaries, resource caps, copied splitter semantics and flood integration.
The normal-message examples are regression fixtures, not a labeled
representative corpus. No real precision/recall, latency or live Telegram/TOR
acceptance is claimed. A labeled and privacy-reviewed corpus, permission
revalidation, durable effects, timeout/429 and production thresholds are
still required before acceptance.
