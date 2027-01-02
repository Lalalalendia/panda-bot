import { allowed, configured, validBody, fileLimit } from "./policy.mjs";

const enc = new TextEncoder();
const headers = { "cache-control": "no-store", "x-content-type-options": "nosniff" };
const origin = "https://api.telegram.org";
const fail = (status, kind) => Response.json({ ok: false, source: "gateway", kind }, { status, headers });

function bounded(stream, limit, exact) {
  let total = 0;
  if (!stream) throw new Error("empty body");
  return stream.pipeThrough(new TransformStream({
    transform(chunk, controller) {
      total += chunk.byteLength;
      if (total > limit) throw new RangeError("limit");
      controller.enqueue(chunk);
    },
    flush() {
      if (exact !== undefined && total !== exact) throw new Error("incomplete body");
    },
  }));
}

async function parse(message, max) {
  const size = message.headers.get("content-length");
  if (size !== null && (!/^\d+$/.test(size) || Number(size) > max)) throw new RangeError("limit");
  return new Response(bounded(message.body, max)).json();
}

function safeError(data, status) {
  if (!Number.isInteger(data.error_code) || data.error_code < 400 || data.error_code > 599) {
    return fail(502, "unknown");
  }
  const parameters = {};
  const { retry_after, migrate_to_chat_id } = data.parameters ?? {};
  if (Number.isSafeInteger(retry_after) && retry_after > 0) parameters.retry_after = retry_after;
  if (Number.isSafeInteger(migrate_to_chat_id)) parameters.migrate_to_chat_id = migrate_to_chat_id;
  // Telegram descriptions may echo request contents or credentials.
  return Response.json({ source: "telegram", ok: false, error_code: data.error_code, parameters },
    { status: status >= 400 ? status : data.error_code, headers });
}

async function file(fetcher, env, meta, signal) {
  const path = meta?.file_path;
  if (typeof path !== "string" || !/^[A-Za-z0-9_-]+\/[A-Za-z0-9_-]+\.[A-Za-z0-9_]{1,16}$/.test(path)) {
    return fail(502, "invalid_path");
  }
  const size = meta.file_size;
  if (!Number.isSafeInteger(size) || size <= 0 || size > fileLimit) return fail(413, "file_size");
  const res = await fetcher(origin + "/file/bot" + env.BOT_TOKEN + "/" + path,
    { method: "GET", signal, redirect: "error", cache: "no-store" });
  const advertised = res.headers.get("content-length");
  if (res.status !== 200 || (advertised !== null && Number(advertised) !== size)) {
    return fail(502, "file_unavailable");
  }
  return new Response(bounded(res.body, size, size), {
    headers: { ...headers, "content-type": "application/octet-stream", "x-panda-size": String(size) },
  });
}

// Construct multipart locally. The caller can supply bytes, never arbitrary form fields.
function photo(stream, chat, length) {
  const boundary = "panda" + crypto.randomUUID().replaceAll("-", "");
  const prefix = "--" + boundary + '\r\nContent-Disposition: form-data; name="chat_id"\r\n\r\n'
    + chat + "\r\n--" + boundary
    + '\r\nContent-Disposition: form-data; name="photo"; filename="cover.jpg"\r\nContent-Type: image/jpeg\r\n\r\n';
  const body = bounded(stream, fileLimit, length).pipeThrough(new TransformStream({
    start(controller) { controller.enqueue(enc.encode(prefix)); },
    flush(controller) { controller.enqueue(enc.encode("\r\n--" + boundary + "--\r\n")); },
  }));
  return { body, type: "multipart/form-data; boundary=" + boundary };
}

export async function handle(request, env, fetcher, equal, timeout = ms => AbortSignal.timeout(ms)) {
  if (!configured(env)) return fail(503, "configuration");
  const auth = enc.encode(request.headers.get("authorization") ?? "");
  const expected = enc.encode("Bearer " + env.GATEWAY_KEY);
  if (auth.length !== expected.length || !equal(auth, expected)) return fail(401, "unauthorized");
  const u = new URL(request.url);
  const route = /^\/v1\/(test|production)\/(tor|admin|promo)\/([A-Za-z]+)$/.exec(u.pathname);
  if (request.method !== "POST" || u.search || !route || route[1] !== env.STAGE
    || route[2] !== env.PROFILE || !allowed(env.PROFILE, route[3])) return fail(403, "route");
  const method = route[3];
  // Bind the requested sender to this Worker's configured token before handoff.
  if (method === "sendMessage" && request.headers.get("x-panda-bot") !== env.BOT_ID) {
    return fail(403, "identity");
  }
  const type = request.headers.get("content-type")?.split(";")[0].trim();
  let payload;
  if (type === "image/jpeg" && method === "sendPhoto") {
    const chat = request.headers.get("x-panda-chat");
    const length = Number(request.headers.get("content-length"));
    if (!chat || String(Number(chat)) !== chat || !validBody(env, method, { chat_id: Number(chat), photo: "upload" })) {
      return fail(403, "chat");
    }
    if (!request.body || !Number.isSafeInteger(length) || length < 1 || length > fileLimit) {
      return fail(413, "file_size");
    }
    payload = photo(request.body, chat, length);
  } else {
    if (type !== "application/json") return fail(415, "media");
    try {
      const body = await parse(request, 64 * 1024);
      if (!validBody(env, method, body)) return fail(400, "input");
      payload = { body: JSON.stringify(body), type: "application/json" };
    } catch (e) {
      return e instanceof RangeError ? fail(413, "size") : fail(400, "input");
    }
  }
  const upstream = method === "download" ? "getFile" : method;
  try {
    const signal = timeout(method === "getUpdates" ? 60000 : 30000);
    const res = await fetcher(origin + "/bot" + env.BOT_TOKEN + "/" + upstream, {
      method: "POST", headers: { "content-type": payload.type }, body: payload.body,
      redirect: "error", cache: "no-store", signal,
    });
    if (res.status >= 500 || (res.status >= 300 && res.status < 400)) return fail(502, "unknown");
    const data = await parse(res, method === "getUpdates" ? 8 * 1024 * 1024 : 512 * 1024);
    if (data?.ok === false) return safeError(data, res.status);
    if (!res.ok || data?.ok !== true || data.result == null) return fail(502, "unknown");
    if (method === "getMe" && String(data.result.id) !== env.BOT_ID) return fail(502, "identity");
    if (method === "getWebhookInfo") {
      // Webhook URL and diagnostics can contain secrets, only expose polling readiness.
      if (typeof data.result.url !== "string") return fail(502, "unknown");
      data.result = { configured: data.result.url.length > 0 };
    }
    if (method === "download") return await file(fetcher, env, data.result, signal);
    const result = JSON.stringify({ ok: true, source: "telegram", result: data.result });
    if (result.includes(env.BOT_TOKEN) || result.includes(env.GATEWAY_KEY)) return fail(502, "unknown");
    return new Response(result, { headers: { ...headers, "content-type": "application/json" } });
  } catch {
    // No implicit retry, even after a timeout. The sender reconciles this receipt.
    return fail(502, "unknown");
  }
}

export default {
  fetch(request, env) {
    return handle(request, env, fetch, (a, b) => crypto.subtle.timingSafeEqual(a, b));
  },
};
