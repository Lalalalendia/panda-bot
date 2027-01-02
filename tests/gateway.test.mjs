import test from "node:test";
import assert from "node:assert/strict";
import { timingSafeEqual } from "node:crypto";
import { handle } from "../workers/gateway/index.mjs";
import { fileLimit } from "../workers/gateway/policy.mjs";

const env = {
  PROFILE: "admin", BOT_ID: "10001", STAGE: "test", TEST_CHAT: "-2",
  BOT_TOKEN: "10001:" + "a".repeat(32), GATEWAY_KEY: "b".repeat(40),
};
const ok = result => Response.json({ ok: true, result });
const unreachable = () => { throw new Error("unexpected network"); };
const message = { text: "hello", chat_id: -2 };
const meta = { file_id: "abc" };
const poll = { offset: 0, timeout: 50, limit: 50, allowed_updates: ["message"] };

function call(method, body, send = unreachable, settings = {}) {
  const { profile = "admin", headers, bindings, stage = "test", timer } = settings;
  const request = new Request("https://worker.invalid/v1/" + stage + "/" + profile + "/" + method, {
    method: "POST",
    headers: {
      "content-type": "application/json",
      authorization: "Bearer " + env.GATEWAY_KEY, "x-panda-bot": env.BOT_ID, ...headers,
    },
    body: typeof body === "string" ? body : JSON.stringify(body),
  });
  return handle(request, { ...env, PROFILE: profile, ...bindings }, send, timingSafeEqual, timer);
}

test("no upstream calls for wrong auth, environment, bot, profile or recipient", async () => {
  let count = 0;
  const send = () => { count++; return ok(true); };
  for (const settings of [
    { headers: { authorization: "Bearer " + "c".repeat(40) } },
    { headers: { authorization: "" } },
    { stage: "production" }, { bindings: { PROFILE: "promo" } },
    { bindings: { BOT_ID: "10002" } }, { bindings: { TEST_CHAT: "-3" } },
    { bindings: { GATEWAY_KEY: "" } },
  ]) assert.equal((await call("sendMessage", message, send, settings)).ok, false);
  assert.equal(count, 0);
});

test("profile method boundaries and no URLs in photo inputs", async () => {
  for (const method of ["banChatMember", "sendPhoto", "getFile", "setWebhook",
    "deleteWebhook", "constructor", "getMe?url=evil"]) {
    assert.equal((await call(method, message)).status, 403);
  }
  assert.equal((await call("banChatMember", message, () => ok(true), { profile: "promo" })).status, 200);
  assert.equal((await call("sendPhoto", { ...message, photo: "https://x.invalid" },
    unreachable, { profile: "promo" })).status, 400);
});

test("fixed origin, exact headers, no forwarding of bearer or caching", async () => {
  let captured;
  const res = await call("sendMessage", message, (address, init) => {
    captured = { address, init };
    return ok({ message_id: 1 });
  });
  assert.equal(captured.address, "https://api.telegram.org/bot" + env.BOT_TOKEN + "/sendMessage");
  assert.deepEqual(captured.init.headers, { "content-type": "application/json" });
  assert.equal(captured.init.redirect, "error");
  assert.equal(res.headers.get("cache-control"), "no-store");
  assert.equal((await res.json()).result.message_id, 1);
});

test("redact upstream details, preserve retry and migration semantics", async () => {
  const parameters = { retry_after: 12345, migrate_to_chat_id: -123 };
  const res = await call("sendMessage", message, () => Response.json({
    ok: false, error_code: 429, parameters, description: env.BOT_TOKEN,
  }, { status: 429 }));
  assert.equal(res.status, 429);
  assert.deepEqual(await res.json(), { ok: false, source: "telegram", error_code: 429, parameters });
});

test("ambiguous response never retries or discloses credentials", async () => {
  for (const fixture of [
    () => { throw new Error(env.BOT_TOKEN); },
    () => Response.redirect("https://other.invalid"),
    () => new Response(env.GATEWAY_KEY, { status: 503 }),
    () => new Response("broken"), () => ok(env.BOT_TOKEN), () => ok(env.GATEWAY_KEY),
  ]) {
    let calls = 0;
    const res = await call("sendMessage", message, () => { calls++; return fixture(); });
    assert.equal(calls, 1);
    assert.deepEqual(await res.json(), { ok: false, source: "gateway", kind: "unknown" });
  }
});

test("bound input and verify identity", async () => {
  assert.equal((await call("getMe", "x".repeat(65537))).status, 413);
  assert.equal((await call("getMe", "{")).status, 400);
  assert.equal((await call("getMe", {}, () => ok({ id: 2 }))).status, 502);
  assert.equal((await call("getMe", {}, () => ok({ id: 10001 }))).status, 200);
});

test("polling allows large replies but no offset reset or implicit update types", async () => {
  for (const bad of [{ offset: -1 }, { timeout: 51 }, { limit: 0 }, { allowed_updates: [] },
    { allowed_updates: ["chat_member"] }, { extra: true }]) {
    assert.equal((await call("getUpdates", { ...poll, ...bad })).status, 400);
  }
  let timeout;
  const res = await call("getUpdates", poll, () => ok([{ text: "x".repeat(600000) }]),
    { timer: ms => { timeout = ms; return AbortSignal.timeout(ms); } });
  assert.equal(timeout, 60000);
  assert.equal((await res.json()).result[0].text.length, 600000);
});

test("timeout has unknown result even after request handoff", async () => {
  const res = await call("sendMessage", message, (_, init) => {
    init.signal.throwIfAborted();
    return ok(true);
  }, { timer: () => AbortSignal.abort() });
  assert.equal((await res.json()).kind, "unknown");
});

test("Worker builds multipart with a fixed destination", async () => {
  let form;
  const res = await call("sendPhoto", "abc", async (_, init) => {
    form = await new Response(init.body, { headers: init.headers }).formData();
    return ok(true);
  }, { profile: "promo", headers: { "content-type": "image/jpeg", "content-length": "3", "x-panda-chat": "-2" } });
  assert.equal(res.status, 200);
  assert.equal(form.get("chat_id"), "-2");
  assert.equal(await form.get("photo").text(), "abc");
});

test("download only via getFile, no path or size supplied by caller", async () => {
  const tor = { profile: "tor" };
  assert.equal((await call("download", { ...meta, path: "x" }, unreachable, tor)).status, 400);
  for (const [file_path, file_size, status] of [
    ["../a.zip", 3, 502], ["https://other.invalid", 3, 502],
    ["documents/a.zip", fileLimit + 1, 413],
  ]) {
    let n = 0;
    const res = await call("download", meta, () => { n++; return ok({ file_path, file_size }); }, tor);
    assert.equal(res.status, status);
    assert.equal(n, 1);
  }
  for (const data of ["aa", "abc", "abcd"]) {
    const res = await call("download", meta, (address, init) => init.method === "POST"
      ? ok({ file_path: "documents/a.zip", file_size: 3 })
      : new Response(data), tor);
    if (data === "abc") assert.equal(await res.text(), data);
    else await assert.rejects(res.arrayBuffer());
  }
});

test("webhook check omits webhook URL and diagnostics", async () => {
  const res = await call("getWebhookInfo", {}, () => ok({
    url: "https://sensitive.invalid/path", last_error_message: env.BOT_TOKEN,
  }));
  assert.deepEqual((await res.json()).result, { configured: true });
});

test("replay until offset advances, including loss of a successful poll response", async () => {
  const pending = [{ update_id: 8 }, { update_id: 9 }];
  let lost = true;
  function bot(_, init) {
    const { offset, limit } = JSON.parse(init.body);
    while (pending[0]?.update_id < offset) pending.shift();
    if (lost) { lost = false; throw new Error("transport"); }
    return ok(pending.slice(0, limit));
  }
  assert.equal((await call("getUpdates", poll, bot)).status, 502);
  for (const [offset, expected] of [[0, [8, 9]], [0, [8, 9]], [9, [9]], [10, []]]) {
    const res = await call("getUpdates", { ...poll, offset }, bot);
    assert.deepEqual((await res.json()).result.map(item => item.update_id), expected);
  }
});

test("sendMessage requires the exact configured bot before forwarding", async () => {
  let calls = 0;
  for (const id of [null, "10002", "010001", "10001, 10002"]) {
    const headers = { authorization: "Bearer " + env.GATEWAY_KEY, "content-type": "application/json" };
    if (id !== null) headers["x-panda-bot"] = id;
    const req = new Request("https://worker.invalid/v1/test/admin/sendMessage", {
      method: "POST", headers, body: JSON.stringify(message),
    });
    const res = await handle(req, env, () => { calls++; return ok(true); }, timingSafeEqual);
    assert.equal(res.status, 403);
  }
  assert.equal(calls, 0);
});
