// OpenCluely web: answer app + usage dashboard on one Cloudflare Worker.
// Secrets (set with `wrangler secret put`): ACCESS_CODE, GROQ_API_KEY, OPENROUTER_API_KEY, GEMINI_API_KEY.
// Nothing secret is stored in this file or in the page.
import { APP_HTML, DASH_HTML } from "./pages.js";

const SYSTEM =
  "You are a fast, accurate assistant. Answer the question directly. For code, give a short explanation and a correct, complete solution with complexity. Keep it concise.";

const PROVIDERS = [
  { id: "groq", model: "openai/gpt-oss-120b", vision: false },
  { id: "openrouter", model: "openrouter/free", vision: true },
  { id: "gemini", model: "gemini-2.5-flash", vision: true },
];

const json = (obj, status = 200) =>
  new Response(JSON.stringify(obj), {
    status,
    headers: { "content-type": "application/json", "cache-control": "no-store" },
  });

function safeEqual(a, b) {
  if (typeof a !== "string" || typeof b !== "string" || a.length !== b.length) return false;
  let d = 0;
  for (let i = 0; i < a.length; i++) d |= a.charCodeAt(i) ^ b.charCodeAt(i);
  return d === 0;
}

function authed(request, env) {
  const code = request.headers.get("x-access-code") || "";
  return Boolean(env.ACCESS_CODE) && safeEqual(code, env.ACCESS_CODE);
}

async function callOpenAICompat(url, key, model, messages, extraHeaders = {}) {
  const res = await fetch(url, {
    method: "POST",
    headers: { "content-type": "application/json", authorization: `Bearer ${key}`, ...extraHeaders },
    body: JSON.stringify({ model, messages, temperature: 0.2, max_tokens: 2048 }),
  });
  if (!res.ok) throw new Error(`HTTP ${res.status}`);
  const data = await res.json();
  const text = data?.choices?.[0]?.message?.content;
  if (!text) throw new Error("empty response");
  return text;
}

async function callGemini(key, model, history, image) {
  const contents = history.map((m, i) => {
    const parts = [{ text: m.content }];
    if (image && i === history.length - 1 && m.role === "user") {
      parts.push({ inline_data: { mime_type: image.mime, data: image.data } });
    }
    return { role: m.role === "assistant" ? "model" : "user", parts };
  });
  const res = await fetch(
    `https://generativelanguage.googleapis.com/v1beta/models/${model}:generateContent`,
    {
      method: "POST",
      headers: { "content-type": "application/json", "x-goog-api-key": key },
      body: JSON.stringify({ systemInstruction: { parts: [{ text: SYSTEM }] }, contents }),
    },
  );
  if (!res.ok) throw new Error(`HTTP ${res.status}`);
  const data = await res.json();
  const text = data?.candidates?.[0]?.content?.parts?.map((p) => p.text || "").join("");
  if (!text) throw new Error("empty response");
  return text;
}

function withImage(history, image) {
  if (!image) return history.map((m) => ({ role: m.role, content: m.content }));
  return history.map((m, i) =>
    i === history.length - 1 && m.role === "user"
      ? {
          role: "user",
          content: [
            { type: "text", text: m.content },
            { type: "image_url", image_url: { url: `data:${image.mime};base64,${image.data}` } },
          ],
        }
      : { role: m.role, content: m.content },
  );
}

async function record(env, entry) {
  if (!env.STATS) return;
  try {
    const raw = await env.STATS.get("log");
    const log = raw ? JSON.parse(raw) : [];
    log.push(entry);
    while (log.length > 300) log.shift();
    await env.STATS.put("log", JSON.stringify(log));
  } catch (_) {
    /* stats are best effort */
  }
}

async function handleAsk(request, env) {
  let body;
  try {
    body = await request.json();
  } catch (_) {
    return json({ error: "bad json" }, 400);
  }
  const history = Array.isArray(body.messages) ? body.messages.slice(-20) : [];
  if (!history.length || history[history.length - 1].role !== "user") {
    return json({ error: "last message must be from the user" }, 400);
  }
  for (const m of history) {
    if (typeof m.content !== "string" || m.content.length > 20000) return json({ error: "bad message" }, 400);
  }
  let image = null;
  if (body.image && typeof body.image.data === "string" && typeof body.image.mime === "string") {
    if (body.image.data.length > 6_000_000 || !/^image\/(png|jpeg|webp)$/.test(body.image.mime)) {
      return json({ error: "image too large or unsupported" }, 400);
    }
    image = body.image;
  }

  const keys = { groq: env.GROQ_API_KEY, openrouter: env.OPENROUTER_API_KEY, gemini: env.GEMINI_API_KEY };
  const failovers = [];
  for (const p of PROVIDERS) {
    if (!keys[p.id]) {
      failovers.push(`${p.id}: no key`);
      continue;
    }
    if (image && !p.vision) {
      failovers.push(`${p.id}: no vision`);
      continue;
    }
    const t0 = Date.now();
    try {
      let text;
      if (p.id === "gemini") text = await callGemini(keys.gemini, p.model, history, image);
      else {
        const msgs = [{ role: "system", content: SYSTEM }, ...withImage(history, image)];
        text =
          p.id === "groq"
            ? await callOpenAICompat("https://api.groq.com/openai/v1/chat/completions", keys.groq, p.model, msgs)
            : await callOpenAICompat("https://openrouter.ai/api/v1/chat/completions", keys.openrouter, p.model, msgs, {
                "x-title": "OpenCluely web",
              });
      }
      const ms = Date.now() - t0;
      await record(env, { ts: Date.now(), provider: p.id, model: p.model, ok: true, ms, failovers, chars: history[history.length - 1].content.length, image: Boolean(image) });
      return json({ text, provider: p.id, model: p.model, ms, failovers });
    } catch (e) {
      failovers.push(`${p.id}: ${e.message}`);
    }
  }
  await record(env, { ts: Date.now(), provider: null, ok: false, ms: 0, failovers, chars: 0, image: Boolean(image) });
  return json({ error: "all providers failed", failovers }, 502);
}

async function handleStats(env) {
  const raw = env.STATS ? await env.STATS.get("log") : null;
  const log = raw ? JSON.parse(raw) : [];
  const per = {};
  for (const p of PROVIDERS) per[p.id] = { calls: 0, ok: 0, totalMs: 0, configured: false };
  per.groq.configured = Boolean(env.GROQ_API_KEY);
  per.openrouter.configured = Boolean(env.OPENROUTER_API_KEY);
  per.gemini.configured = Boolean(env.GEMINI_API_KEY);
  let failedAll = 0;
  let failoverEvents = 0;
  for (const e of log) {
    if (!e.provider) {
      failedAll++;
      continue;
    }
    per[e.provider].calls++;
    if (e.ok) per[e.provider].ok++;
    per[e.provider].totalMs += e.ms;
    if (e.failovers && e.failovers.length) failoverEvents++;
  }
  const out = Object.fromEntries(
    Object.entries(per).map(([k, v]) => [k, { ...v, avgMs: v.ok ? Math.round(v.totalMs / v.ok) : null }]),
  );
  const dayAgo = Date.now() - 24 * 3600 * 1000;
  const hours = Array.from({ length: 24 }, () => 0);
  for (const e of log) {
    if (e.ts >= dayAgo) hours[Math.min(23, Math.floor((e.ts - dayAgo) / 3600000))]++;
  }
  return json({
    total: log.length,
    failedAll,
    failoverEvents,
    providers: out,
    hours,
    recent: log.slice(-40).reverse(),
    order: PROVIDERS.map((p) => ({ id: p.id, model: p.model, vision: p.vision })),
  });
}

export default {
  async fetch(request, env) {
    const url = new URL(request.url);
    if (request.method === "GET" && url.pathname === "/") {
      return new Response(APP_HTML, { headers: { "content-type": "text/html; charset=utf-8", "cache-control": "no-store", "x-robots-tag": "noindex" } });
    }
    if (request.method === "GET" && url.pathname === "/dashboard") {
      return new Response(DASH_HTML, { headers: { "content-type": "text/html; charset=utf-8", "cache-control": "no-store", "x-robots-tag": "noindex" } });
    }
    if (url.pathname.startsWith("/api/")) {
      if (!authed(request, env)) return json({ error: "access code required" }, 401);
      if (request.method === "POST" && url.pathname === "/api/ask") return handleAsk(request, env);
      if (request.method === "GET" && url.pathname === "/api/stats") return handleStats(env);
      return json({ error: "not found" }, 404);
    }
    return new Response("Not found", { status: 404 });
  },
};
