import test from "node:test";
import assert from "node:assert/strict";
import { timingSafeEqual } from "node:crypto";
import { handle } from "../workers/gateway/index.mjs";
import { fileLimit, validBody } from "../workers/gateway/policy.mjs";

const bindings = {
  PROFILE: "tor", BOT_ID: "10001", STAGE: "test", TEST_CHAT: "-2",
  BOT_TOKEN: "10001:" + "x".repeat(32), GATEWAY_KEY: "y".repeat(40),
};

function request(method, body) {
  return new Request("https://worker.invalid/v1/test/tor/" + method, {
    method: "POST",
    headers: { authorization: "Bearer " + bindings.GATEWAY_KEY, "content-type": "application/json",
      "x-panda-bot": bindings.BOT_ID },
    body: JSON.stringify(body),
  });
}

function chunks(size) {
  const block = new Uint8Array(64 * 1024);
  return new ReadableStream({
    pull(controller) {
      if (!size) return controller.close();
      const chunk = block.subarray(0, Math.min(block.length, size));
      controller.enqueue(chunk);
      size -= chunk.byteLength;
    },
  });
}

test("exact 20 MiB stream completes, overrun and short transfer fail at consumer", async () => {
  for (const delta of [0, -1, 1]) {
    const res = await handle(request("download", { file_id: "fixture" }), bindings, (_, init) =>
      init.method === "POST"
        ? Response.json({ ok: true, result: { file_size: fileLimit, file_path: "documents/a.txt" } })
        : new Response(chunks(fileLimit + delta)), timingSafeEqual);
    assert.equal(res.headers.get("x-panda-size"), String(fileLimit));
    async function consume() {
      let count = 0;
      for await (const chunk of res.body) count += chunk.byteLength;
      return count;
    }
    if (delta) await assert.rejects(consume());
    else assert.equal(await consume(), fileLimit);
  }
});

test("bounded parallel simulation accounts for every receipt exactly once", async () => {
  const total = 512;
  const seen = new Set();
  let attempts = 0;
  const receipts = new Map();
  const started = performance.now();
  const submit = async id => {
    const req = request("sendMessage", { chat_id: -2, text: String(id) });
    const res = await handle(req, bindings, async (_, init) => {
      attempts++;
      const current = Number(JSON.parse(init.body).text);
      if (seen.has(current)) throw new Error("duplicate");
      seen.add(current);
      if (current % 8 === 1) throw new Error("lost response");
      if (current % 8 === 2) {
        return Response.json({ ok: false, error_code: 429, parameters: { retry_after: 300 } },
          { status: 429 });
      }
      return Response.json({ ok: true, result: { message_id: current } });
    }, timingSafeEqual);
    const data = await res.json();
    if (id % 8 === 1) assert.equal(data.kind, "unknown");
    else if (id % 8 === 2) assert.equal(data.parameters.retry_after, 300);
    else assert.equal(data.result.message_id, id);
    receipts.set(id, res.status);
  };
  for (let base = 1; base <= total; base += 16) {
    await Promise.all(Array.from({ length: 16 }, (_, n) => submit(base + n)));
  }
  assert.equal(receipts.size, total);
  assert.equal(seen.size, total);
  assert.equal(attempts, total);
  assert.ok(performance.now() - started < 30000, "simulation exceeded CI guard");
});

test("poll boundaries across all profiles and malformed JSON field types", () => {
  const fixture = { offset: 1, limit: 1, timeout: 1, allowed_updates: ["message"] };
  const invalid = [null, true, false, "0", "1", {}, [], -1, 1.5, 1e30];
  for (const PROFILE of ["admin", "tor", "promo"]) {
    const env = { ...bindings, PROFILE };
    for (const field of Object.keys(fixture)) {
      for (const value of invalid) {
        assert.equal(validBody(env, "getUpdates", { ...fixture, [field]: value }), false);
      }
    }
    for (const limit of [0, 1, 50, 100, 101]) {
      for (const timeout of [-1, 0, 1, 50, 51]) {
        assert.equal(validBody(env, "getUpdates", { ...fixture, limit, timeout }),
          limit >= 1 && limit <= 100 && timeout >= 0 && timeout <= 50);
      }
    }
  }
});

test("anonymous poll updates are allowed only for Promo", async () => {
  const update = {
    update_id: 8,
    poll: {
      id: "fixture-poll", question: "Book?",
      options: [{ text: "One", voter_count: 2 }, { text: "Two", voter_count: 3 }],
      total_voter_count: 5, is_closed: true, is_anonymous: true,
      type: "regular", allows_multiple_answers: false,
    },
  };
  const body = { offset: 8, limit: 50, timeout: 25, allowed_updates: ["poll", "poll_answer"] };
  for (const PROFILE of ["promo", "admin", "tor"]) {
    const env = { ...bindings, PROFILE };
    const req = new Request("https://worker.invalid/v1/test/" + PROFILE + "/getUpdates", {
      method: "POST",
      headers: { authorization: "Bearer " + env.GATEWAY_KEY, "content-type": "application/json" },
      body: JSON.stringify(body),
    });
    let calls = 0;
    const res = await handle(req, env, (_, init) => {
      calls++;
      assert.deepEqual(JSON.parse(init.body), body);
      return Response.json({ ok: true, result: [update] });
    }, timingSafeEqual);
    if (PROFILE === "promo") {
      assert.equal(res.status, 200);
      assert.deepEqual((await res.json()).result, [update]);
      assert.equal(calls, 1);
    } else {
      assert.equal(res.status, 400);
      assert.equal(calls, 0);
    }
  }
});
