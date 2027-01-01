import test from "node:test";
import assert from "node:assert/strict";
import { evaluate, maintain, observe, profiles, start, status } from "../monitor.mjs";
import { Observer } from "../index.mjs";

const t = 5000;
function snapshot(profile, time, changes = {}) {
  return {
    version: 1, generation: 1, sequence: time, profile, stage: "test",
    build: "a".repeat(40), sent: time, lastApi: time, lastGateway: time,
    lastPoll: time, lastCycle: time, oldestDue: null, ...changes,
  };
}

function report(state, time, tor = {}) {
  for (const profile of profiles) {
    const input = snapshot(profile, time, profile === "tor" ? tor : {});
    assert.equal(observe(state, "test", profile, input, time), true);
  }
  return evaluate(state, time);
}

test("no invented health before first heartbeat, one batch per incident", () => {
  const state = start(t);
  assert.equal(status(state, "admin", t), "unknown");
  assert.equal(evaluate(state, t + 299), null);
  const event = evaluate(state, t + 300);
  assert.equal(event.events.length, 3);
  assert.equal(evaluate(state, t + 300), null);
  assert.equal(evaluate(state, t + 2099), null);
  assert.equal(evaluate(state, t + 2100).events.filter(e => e.kind === "repeat").length, 3);
  assert.equal(report(state, t + 2101).events.filter(e => e.kind === "recovery").length, 3);
  assert.equal(report(state, t + 2160), null);
});

test("fresh timer cannot hide stale poll, work, API, gateway, or due job", () => {
  for (const key of ["lastPoll", "lastCycle", "lastApi", "lastGateway", "oldestDue"]) {
    const state = start(t);
    report(state, t);
    for (let n = 1; n <= 4; n++) assert.equal(report(state, t + n * 60, { [key]: t }), null);
    assert.deepEqual(report(state, t + 300, { [key]: t }).events, [{ profile: "tor", kind: "down" }]);
    assert.deepEqual(report(state, t + 301).events, [{ profile: "tor", kind: "recovery" }]);
  }
});

test("stale, duplicate, foreign and unrecognised data cannot renew receipt time", () => {
  const state = start(t);
  report(state, t);
  const initial = structuredClone(state);
  for (const patch of [
    { profile: "admin" }, { stage: "production" }, { sequence: t }, { sequence: 0 },
    { extra: "untrusted" }, { sent: t - 120 }, { lastPoll: t + 90 }, { sent: t + 120 },
    { build: "wrong" }, { generation: -3 }, { lastCycle: "untrusted" },
  ]) assert.equal(observe(state, "test", "tor", snapshot("tor", t + 1, patch), t + 1), false);
  assert.deepEqual(state, initial);
  assert.equal(observe(state, "test", "tor", snapshot("tor", t + 2, { generation: 2, sequence: 1 }), t + 2), true);
  assert.equal(observe(state, "test", "tor", snapshot("tor", t + 3), t + 3), false);
});

test("missing metrics stay degraded, idle queue is allowed, maintenance expires", () => {
  const state = start(t);
  report(state, t, { lastPoll: null });
  assert.equal(status(state, "admin", t), "healthy");
  assert.equal(status(state, "tor", t), "degraded");
  assert.equal(maintain(state, "tor", t + 86401, t), false);
  assert.equal(maintain(state, "tor", t + 301, t), true);
  assert.equal(report(state, t + 300, { lastPoll: null }), null);
  assert.deepEqual(report(state, t + 301, { lastPoll: null }).events, [{ profile: "tor", kind: "down" }]);
});

test("daily summary once, attempt history bounded", () => {
  const state = start(t);
  assert.equal(evaluate(state, 86400).summary, true);
  assert.equal(evaluate(state, 86400), null);
  for (let n = 2; n <= 160; n++) assert.equal(evaluate(state, 86400 * n).summary, true);
  assert.equal(state.attempts.length, 128);
});

test("durable transaction precedes alert delivery and restart cannot replay unknown", async () => {
  let saved = start(Math.floor(Date.now() / 1000) - 600);
  let attempts = 0;
  let observed;
  let transaction = false;
  const ctx = { storage: { async transaction(fn) {
    transaction = true;
    const value = await fn({
      get: () => structuredClone(saved),
      put: (_, state) => { saved = structuredClone(state); },
    });
    transaction = false;
    return value;
  } } };
  const env = { STAGE: "test", ALERTS: { fetch(_, init) {
    observed = [transaction, saved.attempts.at(-1).result, JSON.parse(init.body).events.length];
    attempts++;
    throw new Error("response lost");
  } } };
  const tick = () => new Observer(ctx, env).fetch(new Request("https://observer.internal/tick", { method: "POST" }));
  assert.equal((await tick()).status, 502);
  assert.deepEqual(observed, [false, "unknown", 3]);
  assert.equal((await tick()).status, 204);
  assert.equal(attempts, 1);
  assert.equal(saved.attempts[0].result, "unknown");
});
