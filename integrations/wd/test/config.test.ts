import assert from "node:assert/strict";
import { mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { ConfigError, loadConfig, parseEnvFile } from "../src/config.ts";

function envFile(lines: string[]): string {
	const dir = mkdtempSync(join(tmpdir(), "wd-config-"));
	const path = join(dir, "wd.env");
	writeFileSync(path, lines.join("\n"));
	return path;
}

const FULL = ["WD_TELEGRAM_TOKEN=tok-secret-1", "WD_OWNER_CHAT_ID=42", "OPENAI_API_KEY=sk-secret-2", "HIVE_API_KEY=hive-secret-3"];

test("parseEnvFile reads plain, exported and quoted values and skips comments", () => {
	const parsed = parseEnvFile(['# note', 'A=1', 'export B="two words"', "C='3'", "", "bad line"].join("\n"));
	assert.deepEqual([...parsed], [["A", "1"], ["B", "two words"], ["C", "3"]]);
});

test("loadConfig returns the secrets and defaults the model and home", () => {
	const config = loadConfig({ WD_ENV_FILE: envFile(FULL) }, { repoRoot: undefined });
	assert.equal(config.telegramToken, "tok-secret-1");
	assert.equal(config.ownerChatId, "42");
	assert.equal(config.openaiApiKey, "sk-secret-2");
	assert.equal(config.hiveApiKey, "hive-secret-3");
	assert.equal(config.model, "hive/deepseek-ai/DeepSeek-V4.1-Flash-1017");
	assert.match(config.home, /\.waggledance[/\\]wd$/);
});

test("WD_MODEL and WD_HOME override the defaults", () => {
	const config = loadConfig(
		{ WD_ENV_FILE: envFile(FULL), WD_MODEL: "openai/gpt-6.2-astra", WD_HOME: "/tmp/elsewhere" },
		{ repoRoot: undefined },
	);
	assert.equal(config.model, "openai/gpt-6.2-astra");
	assert.equal(config.home, "/tmp/elsewhere");
});

for (const missing of ["WD_TELEGRAM_TOKEN", "WD_OWNER_CHAT_ID"]) {
	test(`a missing ${missing} is named and no value is shown`, () => {
		const lines = FULL.filter((line) => !line.startsWith(`${missing}=`));
		assert.throws(
			() => loadConfig({ WD_ENV_FILE: envFile(lines) }, { repoRoot: undefined }),
			(error: unknown) => {
				assert.ok(error instanceof ConfigError);
				assert.ok(error.message.includes(missing));
				for (const value of ["tok-secret-1", "sk-secret-2", "42"]) assert.ok(!error.message.includes(value));
				return true;
			},
		);
	});
}

test("a missing WD_ENV_FILE is named", () => {
	assert.throws(() => loadConfig({}, { repoRoot: undefined }), /WD_ENV_FILE/);
});

test("an env file inside the repository is refused without reading it", () => {
	const dir = mkdtempSync(join(tmpdir(), "wd-repo-"));
	const path = join(dir, "wd.env");
	writeFileSync(path, FULL.join("\n"));
	let read = false;
	assert.throws(
		() =>
			loadConfig(
				{ WD_ENV_FILE: path },
				{
					repoRoot: dir,
					readFile: () => {
						read = true;
						return "";
					},
				},
			),
		/inside the repository/,
	);
	assert.equal(read, false);
});

test("a chat id that is not an integer is refused without echoing it", () => {
	const lines = ["WD_TELEGRAM_TOKEN=a", "WD_OWNER_CHAT_ID=not-a-number", "OPENAI_API_KEY=b"];
	assert.throws(
		() => loadConfig({ WD_ENV_FILE: envFile(lines) }, { repoRoot: undefined }),
		(error: unknown) => error instanceof ConfigError && !error.message.includes("not-a-number"),
	);
});
