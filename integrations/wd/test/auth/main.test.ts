import assert from "node:assert/strict";
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { test } from "node:test";
import { pathToFileURL } from "node:url";
import { fileCredentialStore } from "../../src/auth.ts";
import { providerOf } from "../../src/config.ts";
import { envFile, fakeTelegram, OWNER, PACKAGE_DIR, spawnTs, tempHome, TOKEN, until } from "../support.ts";
import { syntheticCredential } from "./openai-auth-stub.ts";

const MAIN = join(PACKAGE_DIR, "src", "main.ts");
const STUB = pathToFileURL(join(PACKAGE_DIR, "test", "auth", "fixtures", "stub-openai.ts")).href;
const NO_KEY = [`WD_TELEGRAM_TOKEN=${TOKEN}`, `WD_OWNER_CHAT_ID=${OWNER}`];

function scratch() {
	const root = tempHome();
	return { root, home: join(root, "wd"), fetchLog: join(root, "fetch.jsonl") };
}

function mainEnv(paths: ReturnType<typeof scratch>, api: string, extra: Record<string, string> = {}) {
	return {
		HOME: paths.root,
		NODE_OPTIONS: `--import=${STUB}`,
		WD_TEST_FETCH_LOG: paths.fetchLog,
		WD_ENV_FILE: envFile(NO_KEY),
		WD_HOME: paths.home,
		WD_TELEGRAM_API: api,
		...extra,
	};
}

test("wd starts on a stored subscription credential with no OPENAI_API_KEY and never logs the credential", async () => {
	const paths = scratch();
	const credential = syntheticCredential("seeded", Date.now() + 3_600_000);
	assert.equal(credential.type, "oauth");
	await fileCredentialStore(paths.home).modify("openai-codex", async () => credential);
	const secrets = [credential.access, credential.refresh, TOKEN, OWNER];
	const telegram = await fakeTelegram([], { pollError: `Conflict: ${credential.access} ${credential.refresh}` });
	try {
		const run = spawnTs(MAIN, [], mainEnv(paths, telegram.api, { WD_MODEL: "openai-codex/gpt-6.1-sol" }));
		await until(() => run.stderr.some((line) => line.includes("telegram poll error")), "a poll error line", 20000);
		await until(() => run.stderr.some((line) => line.includes("wd started")), "the start line");
		run.child.kill("SIGTERM");
		assert.equal(await run.exited, 0);
		const lines = [...run.stdout, ...run.stderr];
		assert.ok(lines.some((line) => line.includes("telegram poll error") && line.includes("[redacted]")), lines.join("\n"));
		for (const line of lines) {
			for (const secret of secrets) assert.ok(!line.includes(secret), `line leaks a credential: ${line}`);
		}
		assert.ok(!existsSync(paths.fetchLog), "wd called the OpenAI token endpoint");
	} finally {
		await telegram.close();
	}
});

for (const model of ["openai-codex/gpt-6.1-sol", "openai/gpt-6-astra"]) {
	const provider = providerOf(model);
	test(`with no credential and no key for ${provider}, wd exits 2 naming wd login and sends nothing`, async () => {
		const paths = scratch();
		const telegram = await fakeTelegram([]);
		try {
			const run = spawnTs(MAIN, [], mainEnv(paths, telegram.api, { WD_MODEL: model }));
			assert.equal(await run.exited, 2);
			assert.match(run.stderr.join("\n"), new RegExp(`no credential for ${provider}: run wd login`));
			assert.deepEqual(telegram.polls, []);
			assert.deepEqual(telegram.sent, []);
			assert.ok(!existsSync(paths.fetchLog) || readFileSync(paths.fetchLog, "utf8") === "");
			for (const line of [...run.stdout, ...run.stderr]) {
				for (const secret of [TOKEN, OWNER]) assert.ok(!line.includes(secret), `line leaks a secret: ${line}`);
			}
		} finally {
			await telegram.close();
		}
	});
}

test("with the default model and no HIVE_API_KEY, wd exits 2 telling the owner to put the key in WD_ENV_FILE", async () => {
	const paths = scratch();
	const telegram = await fakeTelegram([]);
	try {
		const run = spawnTs(MAIN, [], mainEnv(paths, telegram.api));
		assert.equal(await run.exited, 2);
		assert.match(run.stderr.join("\n"), /no credential for hive: put HIVE_API_KEY in WD_ENV_FILE/);
		assert.deepEqual(telegram.polls, []);
	} finally {
		await telegram.close();
	}
});

test("HIVE_API_KEY from WD_ENV_FILE satisfies the credential check and is redacted from logs", async () => {
	const paths = scratch();
	const hiveKey = "hive-key-secret-4";
	const telegram = await fakeTelegram([], { pollError: `Conflict: ${hiveKey}` });
	try {
		const run = spawnTs(MAIN, [], mainEnv(paths, telegram.api, { WD_ENV_FILE: envFile([...NO_KEY, `HIVE_API_KEY=${hiveKey}`]) }));
		await until(() => run.stderr.some((line) => line.includes("telegram poll error")), "a poll error line", 20000);
		run.child.kill("SIGTERM");
		assert.equal(await run.exited, 0);
		const lines = [...run.stdout, ...run.stderr];
		assert.ok(lines.some((line) => line.includes("telegram poll error") && line.includes("[redacted]")), lines.join("\n"));
		for (const line of lines) assert.ok(!line.includes(hiveKey), `line leaks the hive key: ${line}`);
	} finally {
		await telegram.close();
	}
});
