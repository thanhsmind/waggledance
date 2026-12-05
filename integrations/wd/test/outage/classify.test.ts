import assert from "node:assert/strict";
import { test } from "node:test";
import { classify, heldUntil, observe } from "../../src/outage.ts";

const NOW = Date.UTC(2026, 11, 5, 9, 0, 0);

test("the real provider texts map to their cause, and a usage limit carries its resume time", () => {
	const cases: [string, string, ReturnType<typeof classify>][] = [
		["model_error", "You have hit your ChatGPT usage limit (plus plan). Try again in ~42 min.", { cause: "usage_limit", resumeAt: NOW + 42 * 60_000 }],
		["model_error", "You have hit your ChatGPT usage limit (plus plan).", { cause: "usage_limit" }],
		["model_error", "Codex error: The 'gpt-6-astra' model is not supported when using Codex with a ChatGPT account.", { cause: "refused_model" }],
		["model_error", '401 {"error":{"message":"Unauthorized","code":"invalid_token"}}', { cause: "login" }],
		["model_error", "No API key for provider: openai-codex", { cause: "login" }],
		["model_error", "fetch failed", { cause: "provider_down" }],
		["model_error", "connect ECONNREFUSED 127.0.0.1:443", { cause: "provider_down" }],
		["model_error", "502 Bad Gateway", { cause: "provider_down" }],
		["no_model", "", { cause: "refused_model" }],
		["model_error", "Model response ended with stop reason length", { cause: "other" }],
		["model_error", "", { cause: "other" }],
	];
	for (const [reason, detail, expected] of cases) assert.deepEqual(classify(reason, detail, NOW), expected, detail);
});

test("an outage keeps its start across repeated failures, and only a usage limit with a future resume time holds", () => {
	const first = observe(undefined, { cause: "usage_limit", resumeAt: NOW + 60_000 }, NOW);
	assert.deepEqual(first, { cause: "usage_limit", startedAt: NOW, resumeAt: NOW + 60_000, notified: false, closed: false });
	const again = observe({ ...first, notified: true }, { cause: "usage_limit", resumeAt: NOW + 120_000 }, NOW + 5_000);
	assert.deepEqual(again, { cause: "usage_limit", startedAt: NOW, resumeAt: NOW + 120_000, notified: true, closed: false });
	assert.equal(heldUntil(first, NOW), NOW + 60_000);
	assert.equal(heldUntil(first, NOW + 60_000), undefined);
	assert.equal(heldUntil(observe(undefined, { cause: "usage_limit" }, NOW), NOW), undefined);
	assert.equal(heldUntil(observe(undefined, { cause: "refused_model" }, NOW), NOW), undefined);
	assert.equal(heldUntil(undefined, NOW), undefined);
});
