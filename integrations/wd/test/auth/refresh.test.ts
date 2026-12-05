import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { authFile, createWdModels, fileCredentialStore } from "../../src/auth.ts";
import { collectLog, tempHome } from "../support.ts";
import { installOpenAiAuthStub, REFRESHED, type StubCall, syntheticCredential } from "./openai-auth-stub.ts";

test("an expired subscription credential is refreshed through the provider's hook, persisted, and its new tokens are redacted", async () => {
	const home = tempHome();
	const expired = syntheticCredential("expired", Date.now() - 60_000);
	await fileCredentialStore(home).modify("openai-codex", async () => expired);

	const calls: StubCall[] = [];
	const restore = installOpenAiAuthStub((call) => calls.push(call));
	try {
		const { lines, log } = collectLog([]);
		const models = createWdModels(fileCredentialStore(home, log.hide));
		const auth = await models.getAuth("openai-codex");
		assert.equal(auth?.auth.apiKey, REFRESHED.access);
		assert.deepEqual(calls, [{ grant: "refresh_token", code: null, refreshToken: "synthetic-refresh-expired" }]);

		const stored = JSON.parse(readFileSync(authFile(home), "utf8"))["openai-codex"];
		assert.equal(stored.type, "oauth");
		assert.equal(stored.access, REFRESHED.access);
		assert.equal(stored.refresh, REFRESHED.refresh);
		assert.ok(stored.expires > Date.now() + 30 * 60_000);

		assert.equal((await models.getAuth("openai-codex"))?.auth.apiKey, REFRESHED.access);
		assert.equal(calls.length, 1);

		log(`upstream echoed ${REFRESHED.access} and ${REFRESHED.refresh}`);
		assert.deepEqual(lines, ["upstream echoed [redacted] and [redacted]"]);
	} finally {
		restore();
	}
});
