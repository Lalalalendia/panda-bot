import { evaluate, observe, profiles, start } from "./monitor.mjs";

const reply = status => new Response(null, { status, headers: { "cache-control": "no-store" } });
const clock = () => Math.floor(Date.now() / 1000);

function config(env) {
  const keys = profiles.map(p => env["HEARTBEAT_" + p.toUpperCase()]);
  return ["test", "production"].includes(env.STAGE)
    && new Set(keys).size === profiles.length
    && keys.every(key => typeof key === "string" && /^[A-Za-z0-9_-]{32,128}$/.test(key));
}

function instance(env) {
  return env.STATE.get(env.STATE.idFromName("watchdog-v1-" + env.STAGE));
}

async function ingest(request, env) {
  if (!config(env)) return reply(503);
  const u = new URL(request.url);
  const route = /^\/v1\/heartbeat\/(admin|tor|promo)$/.exec(u.pathname);
  if (request.method !== "POST" || !route || u.search) return reply(404);
  const profile = route[1];
  const encoder = new TextEncoder();
  const actual = encoder.encode(request.headers.get("authorization") ?? "");
  const expected = encoder.encode("Bearer " + env["HEARTBEAT_" + profile.toUpperCase()]);
  if (actual.length !== expected.length || !crypto.subtle.timingSafeEqual(actual, expected)) {
    return reply(401);
  }
  if (request.headers.get("content-type") !== "application/json") return reply(415);
  const length = Number(request.headers.get("content-length"));
  if (!Number.isSafeInteger(length) || length < 1 || length > 2048) return reply(413);
  let snapshot;
  try {
    const bytes = await request.arrayBuffer();
    if (bytes.byteLength !== length) return reply(400);
    snapshot = JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(bytes));
  } catch {
    return reply(400);
  }
  // Internal binding only. Do not copy the sender's authorization header.
  return instance(env).fetch("https://observer.internal/" + profile,
    { method: "POST", body: JSON.stringify(snapshot) });
}

export default {
  fetch: ingest,
  async scheduled(_event, env) {
    if (!config(env)) throw new Error("invalid observer configuration");
    const result = await instance(env).fetch("https://observer.internal/tick", { method: "POST" });
    if (!result.ok) throw new Error("watchdog tick failed");
  },
};

// One SQLite-backed Durable Object per environment. No outbound traffic in transactions.
export class Observer {
  constructor(ctx, env) {
    this.storage = ctx.storage;
    this.env = env;
  }

  async fetch(request) {
    const action = new URL(request.url).pathname.slice(1);
    if (request.method !== "POST" || !(action === "tick" || profiles.includes(action))) {
      return reply(404);
    }
    const input = action === "tick" ? null : await request.json();
    const now = clock();
    const decision = await this.storage.transaction(async tx => {
      const state = (await tx.get("v1")) ?? start(now);
      if (action !== "tick" && !observe(state, this.env.STAGE, action, input, now)) {
        return { rejected: true };
      }
      const alert = evaluate(state, now);
      await tx.put("v1", state);
      return { alert };
    });
    if (decision.rejected) return reply(409);
    if (!decision.alert) return reply(204);
    const alert = decision.alert;
    let result = "unknown";
    try {
      // Narrow service binding. No method, recipient or destination in public input.
      const res = await this.env.ALERTS.fetch("https://alerts.internal/v1/incident", {
        method: "POST", headers: { "content-type": "application/json" },
        body: JSON.stringify({ ...alert, stage: this.env.STAGE }),
        signal: AbortSignal.timeout(10000), redirect: "error",
      });
      if (res.status === 204) result = "accepted";
      else if (res.status === 429) result = "limited";
      else if (res.status >= 400 && res.status < 500) result = "rejected";
    } catch {
      // The service may already have accepted the alert.
    }
    await this.storage.transaction(async tx => {
      const state = await tx.get("v1");
      const attempt = state.attempts.find(a => a.id === alert.id);
      if (attempt) {
        attempt.result = result;
        await tx.put("v1", state);
      }
    });
    return reply(result === "accepted" ? 204 : 502);
  }
}
