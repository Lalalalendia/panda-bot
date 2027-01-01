// CORE-005. All timestamps are integral Unix seconds, supplied by the observer.
export const profiles = ["admin", "tor", "promo"];
const grace = 300;
const repeat = 1800;
const fields = ["version", "profile", "stage", "build", "generation", "sequence",
  "sent", "lastPoll", "lastApi", "lastGateway", "lastCycle", "oldestDue"];
const timestamp = value => Number.isSafeInteger(value) && value >= 0;
const positive = value => timestamp(value) && value > 0;
const day = now => Math.floor(now / 86400);

export function start(now) {
  return {
    started: now, lastDay: day(now), records: {}, incidents: {}, maintenance: {},
    attempts: [], serial: 0,
  };
}

function valid(input, stage, profile, now) {
  if (!input || typeof input !== "object" || Array.isArray(input)) return false;
  if (!profiles.includes(profile) || !["test", "production"].includes(stage)) return false;
  if (Object.keys(input).length !== fields.length || !fields.every(k => Object.hasOwn(input, k))) {
    return false;
  }
  if (input.profile !== profile || input.stage !== stage || input.version !== 1
    || typeof input.build !== "string" || !/^[0-9a-f]{40}$/.test(input.build)
    || !positive(input.generation) || !positive(input.sequence)
    || !positive(input.sent) || Math.abs(now - input.sent) > 60) return false;
  return ["lastPoll", "lastApi", "lastGateway", "lastCycle", "oldestDue"]
    .every(k => input[k] === null || (positive(input[k]) && input[k] <= input.sent));
}

function componentAge(input, key, now) {
  const value = input[key];
  if (value === null) return Infinity;
  // Bound a fast client clock to the observer's receipt time.
  return Math.max(0, now - value, input.sent - value);
}

function healthy(input, now) {
  return ["lastPoll", "lastApi", "lastGateway", "lastCycle"]
    .every(k => componentAge(input, k, now) < grace)
    && (input.oldestDue === null || componentAge(input, "oldestDue", now) < grace);
}

export function observe(state, stage, profile, input, now) {
  if (!valid(input, stage, profile, now)) return false;
  const previous = state.records[profile];
  if (previous && (input.generation < previous.generation
    || (input.generation === previous.generation && input.sequence <= previous.sequence)
    || now < previous.received || input.sent < previous.sent)) return false;
  // A fresh timer cannot renew the useful-work timestamp of a stalled component.
  const baseline = previous?.lastHealthy ?? state.started;
  const lastHealthy = healthy(input, now)
    ? Math.max(baseline, Math.min(now, input.lastPoll, input.lastApi, input.lastGateway, input.lastCycle,
      input.oldestDue ?? now))
    : baseline;
  state.records[profile] = { ...input, received: now, lastHealthy };
  return true;
}

export function status(state, profile, now) {
  if (state.maintenance[profile] > now) return "maintenance";
  const record = state.records[profile];
  if (!record) return now - state.started >= grace ? "down" : "unknown";
  if (now - record.lastHealthy >= grace || now - record.received >= grace) return "down";
  if (now - record.received > 90 || !healthy(record, now)) return "degraded";
  return "healthy";
}

// Called only by trusted configuration. An elapsed deadline cannot suspend monitoring.
export function maintain(state, profile, until, now) {
  if (!profiles.includes(profile) || !positive(until) || until <= now || until > now + 86400) {
    return false;
  }
  state.maintenance[profile] = until;
  return true;
}

export function evaluate(state, now) {
  const events = [];
  const snapshot = {};
  for (const profile of profiles) {
    const current = status(state, profile, now);
    snapshot[profile] = current;
    const opened = state.incidents[profile];
    if (current === "maintenance") continue;
    if (current === "down" && !opened) {
      state.incidents[profile] = { opened: now, last: now };
      events.push({ profile, kind: "down" });
    } else if (current === "down" && now - opened.last >= repeat) {
      opened.last = now;
      events.push({ profile, kind: "repeat" });
    } else if (opened && current === "healthy") {
      delete state.incidents[profile];
      events.push({ profile, kind: "recovery" });
    }
  }
  const summary = day(now) > state.lastDay;
  if (summary) state.lastDay = day(now);
  if (!summary && !events.length) return null;
  // A single batch for a shared outage. No raw heartbeat is forwarded.
  const id = ++state.serial;
  const alert = { id, at: now, events, summary, snapshot };
  // Unknown is durable before invoking the external service. No automatic replay.
  state.attempts.push({ ...alert, result: "unknown" });
  if (state.attempts.length > 128) state.attempts.shift();
  return alert;
}
