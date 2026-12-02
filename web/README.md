# OpenCluely web

Answer app (`/`) and usage dashboard (`/dashboard`) on one Cloudflare Worker (free tier).
Calls Groq, then OpenRouter, then Gemini. Access-code gated. Only metadata is logged.

Deploy: set secrets with `npx wrangler secret put` for ACCESS_CODE, GROQ_API_KEY, OPENROUTER_API_KEY, GEMINI_API_KEY, create a KV namespace, put its id in wrangler.toml, then `npx wrangler deploy`.
No keys live in this repo.
