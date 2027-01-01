const common = [
  "getMe", "getWebhookInfo", "getUpdates", "sendMessage", "editMessageText",
  "answerCallbackQuery",
];
const profiles = new Map([
  ["tor", new Set([...common, "getFile", "download"])],
  ["admin", new Set(common)],
  ["promo", new Set([...common, "getChat", "getChatMember", "getChatMemberCount",
    "approveChatJoinRequest", "declineChatJoinRequest", "restrictChatMember",
    "banChatMember", "unbanChatMember", "deleteMessage", "sendPhoto", "sendPoll"])],
]);
const baseUpdates = ["message", "callback_query", "my_chat_member"];
const extraUpdates = ["chat_join_request", "chat_member", "poll", "poll_answer",
  "channel_post", "edited_message", "edited_channel_post"];
export const fileLimit = 20 * 1024 * 1024;
export const fileId = /^[a-zA-Z0-9_-]{1,512}$/;
const decimal = /^-?[1-9]\d{0,15}$/;

export function configured(env) {
  return profiles.has(env.PROFILE) && ["test", "production"].includes(env.STAGE)
    && typeof env.GATEWAY_KEY === "string" && /^[A-Za-z0-9_-]{32,128}$/.test(env.GATEWAY_KEY)
    && typeof env.BOT_TOKEN === "string" && /^[1-9]\d{4,15}:[A-Za-z0-9_-]{24,128}$/.test(env.BOT_TOKEN)
    && env.BOT_TOKEN.split(":")[0] === env.BOT_ID
    && (env.STAGE !== "test" || (typeof env.TEST_CHAT === "string" && decimal.test(env.TEST_CHAT)));
}

export function allowed(profile, method) {
  return profiles.get(profile)?.has(method) === true;
}

export function validBody(env, method, body) {
  if (!body || typeof body !== "object" || Array.isArray(body)) return false;
  if (method === "getUpdates") {
    // Negative offsets discard updates. The caller must commit an inbox first.
    const types = env.PROFILE === "promo" ? baseUpdates.concat(extraUpdates) : baseUpdates;
    return Number.isSafeInteger(body.offset) && body.offset >= 0
      && Number.isInteger(body.limit) && body.limit >= 1 && body.limit <= 100
      && Number.isInteger(body.timeout) && body.timeout >= 0 && body.timeout <= 50
      && Array.isArray(body.allowed_updates) && body.allowed_updates.length > 0
      && body.allowed_updates.every(t => types.includes(t))
      && Object.keys(body).length === 4;
  }
  if (method === "getMe" || method === "getWebhookInfo") return Object.keys(body).length === 0;
  if (method === "getFile" || method === "download") {
    return Object.keys(body).length === 1 && typeof body.file_id === "string" && fileId.test(body.file_id);
  }
  if (method === "answerCallbackQuery") {
    return typeof body.callback_query_id === "string" && body.callback_query_id.length > 0
      && !("url" in body);
  }
  if (!Number.isSafeInteger(body.chat_id) || body.chat_id === 0) return false;
  if (env.STAGE === "test" && String(body.chat_id) !== env.TEST_CHAT) return false;
  if (method === "sendPhoto" && (typeof body.photo !== "string" || !fileId.test(body.photo))) return false;
  return !("business_connection_id" in body || "inline_message_id" in body);
}
