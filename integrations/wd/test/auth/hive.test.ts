import assert from "node:assert/strict";
import { mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { createWdModels, fileCredentialStore, hasCredential } from "../../src/auth.ts";
import { loadConfig, providerOf } from "../../src/config.ts";
import { tempHome } from "../support.ts";

const HIVE_MODEL = "hive/deepseek-ai/DeepSeek-V4.1-Flash-1017";

function envFile(lines: string[]): string {
	const path = join(mkdtempSync(join(tmpdir(), "wd-hive-")), "wd.env");
	writeFileSync(path, lines.join("\n"));
	return path;
}

function emptyStore() {
	return fileCredentialStore(join(tempHome(), "wd"));
}

async function withHiveKey<T>(value: string | undefined, body: () => Promise<T>): Promise<T> {
	const before = process.env.HIVE_API_KEY;
	if (value === undefined) delete process.env.HIVE_API_KEY;
	else process.env.HIVE_API_KEY = value;
	try {
		return await body();
	} finally {
		if (before === undefined) delete process.env.HIVE_API_KEY;
		else process.env.HIVE_API_KEY = before;
	}
}

test("without WD_MODEL the config picks the Hive DeepSeek model and reads HIVE_API_KEY from the env file", () => {
	const config = loadConfig(
		{ WD_ENV_FILE: envFile(["WD_TELEGRAM_TOKEN=tok-1", "WD_OWNER_CHAT_ID=7", "HIVE_API_KEY=hive-from-file"]) },
		{ repoRoot: undefined },
	);
	assert.equal(config.model, HIVE_MODEL);
	assert.equal(config.hiveApiKey, "hive-from-file");
	assert.equal(config.openaiApiKey, undefined);
});

test("the default model resolves to the hive provider on TheHive's OpenAI-compatible endpoint", () => {
	const models = createWdModels(emptyStore());
	const provider = providerOf(HIVE_MODEL);
	assert.equal(provider, "hive");
	const model = models.getModel(provider, HIVE_MODEL.slice(provider.length + 1));
	assert.ok(model, "hive model is not registered");
	assert.equal(model.id, "deepseek-ai/DeepSeek-V4.1-Flash-1017");
	assert.equal(model.provider, "hive");
	assert.equal(model.api, "openai-completions");
	assert.equal(model.baseUrl, "https://api-cdn.thehive.ai/api/v3");
});

test("HIVE_API_KEY in the process env counts as a hive credential", async () => {
	await withHiveKey("hive-env-secret", async () => {
		const store = emptyStore();
		assert.equal(await hasCredential(store, createWdModels(store), "hive"), true);
	});
});

test("with no HIVE_API_KEY and an empty store there is no hive credential", async () => {
	await withHiveKey(undefined, async () => {
		const store = emptyStore();
		assert.equal(await hasCredential(store, createWdModels(store), "hive"), false);
	});
});
