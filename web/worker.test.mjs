import test from "node:test";
import assert from "node:assert/strict";
import worker from "./worker.js";

for (const path of ["/", "/dashboard"]) {
  test("serves " + path + " without a model provider", async () => {
    const response = await worker.fetch(new Request("https://example.org" + path), {});
    assert.equal(response.status, 200);
    assert.match(response.headers.get("content-type"), /text\/html/);
    assert.match(await response.text(), /<body/i);
  });
}
test("provider routes require access before processing", async () => {
  for (const path of ["/api/ask", "/v1/chat/completions", "/v1/audio/transcriptions"]) {
    const response = await worker.fetch(new Request("https://example.org" + path, { method: "POST" }), {});
    assert.equal(response.status, 401);
  }
});
