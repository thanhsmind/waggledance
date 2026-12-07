import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { runCli } from "../../src/agent.ts";
import { DEFAULT_MODEL } from "../../src/config.ts";
import { clearOutage, writeOutage } from "../../src/outage.ts";
import { WD_PROMPT } from "../../src/prompt.ts";
import { Spool } from "../../src/spool.ts";
import { createWdTools } from "../../src/tools/index.ts";
import { API_KEY, PACKAGE_DIR, TOKEN } from "../support.ts";

const ACCESS = "oauth-access-cccccccc";
const REFRESH = "oauth-refresh-dddddddd";
const PROVIDER_KEY = "sk-provider-eeeeeeee";
const CHAT = "chat-77-y";
const SECRETS = [ACCESS, REFRESH, PROVIDER_KEY, TOKEN, API_KEY, CHAT];
const STARTED = 1_800_000_000_000;
const RESUME = STARTED + 5 * 3_600_000;
const EXPIRES = STARTED + 86_400_000;
const PI_BYTES = Buffer.from("pi durable store stand-in\u0000\u0001");
const PERSISTENT = ["auth.json", "pi.sqlite", "spool.db", "wd.lock"];

type Home = { readonly dir: string; readonly home: string; readonly envFile: string };

type Report = {
	process: { running: boolean; pid: number | null };
	model: { name: string; from: string };
	outage: { cause: string; startedAt: number; resumeAt: number | null } | null;
	logins: { provider: string; type: string; expiresAt: number | null }[];
	spool: { source: string; status: string; count: number }[];
	failed: { key: string; reason: string }[];
	dead: string[];
};

function seed(): Home {
	const dir = mkdtempSync(join(tmpdir(), "wd-status-report-"));
	const home = join(dir, "wd");
	mkdirSync(home);
	const spool = Spool.open(join(home, "spool.db"));
	const rows = [
		{ key: "tg-ok", source: "main", deliver: true },
		{ key: "tg-dead", source: "main", deliver: true },
		{ key: "tg-wait", source: "main", deliver: true },
		{ key: "board-ok", source: "board", deliver: false },
		{ key: "board-bad", source: "board", deliver: false },
		{ key: "tg-bad", source: "main", deliver: true },
	];
	for (const row of rows) spool.insert({ ...row, text: "t", conversation: "owner" });
	for (const row of spool.runnable()) {
		if (row.key.endsWith("-ok")) spool.finish(row.seq, "done", "fine");
		if (row.key === "tg-dead") {
			spool.finish(row.seq, "done", "fine");
			spool.setDelivered(row.seq, 2);
		}
		if (row.key.endsWith("-bad")) spool.finish(row.seq, "failed", `token ${TOKEN} key ${API_KEY} to ${CHAT}`);
	}
	writeOutage(spool, { cause: "usage_limit", startedAt: STARTED, resumeAt: RESUME, notified: true, closed: false });
	spool.close();
	writeFileSync(
		join(home, "auth.json"),
		JSON.stringify({
			"openai-codex": { type: "oauth", access: ACCESS, refresh: REFRESH, expires: EXPIRES },
			openai: { type: "api_key", key: PROVIDER_KEY },
		}),
		{ mode: 0o600 },
	);
	writeFileSync(join(home, "pi.sqlite"), PI_BYTES);
	writeFileSync(join(home, "wd.lock"), String(process.pid));
	const envFile = join(dir, "wd.env");
	writeFileSync(envFile, `WD_TELEGRAM_TOKEN=${TOKEN}\nWD_OWNER_CHAT_ID=${CHAT}\nOPENAI_API_KEY=${API_KEY}\n`);
	return { dir, home, envFile };
}

function bytes(home: string): Map<string, string> {
	return new Map(PERSISTENT.map((name) => [name, readFileSync(join(home, name)).toString("base64")]));
}

async function status(home: string, env: Record<string, string>, json: boolean): Promise<string> {
	const result = await runCli(json ? ["status", "--json"] : ["status"], async () => "", { env: { WD_HOME: home, ...env } });
	assert.equal(result.code, 0, result.stdout);
	return result.stdout;
}

function deadPid(): number {
	const child = spawnSync(process.execPath, ["-e", ""]);
	assert.equal(child.status, 0);
	return child.pid as number;
}

test("wd status --json reports the live lock, model, open outage, logins, counts, failures and dead parts", async () => {
	const { dir, home, envFile } = seed();
	try {
		const report = JSON.parse(await status(home, { WD_ENV_FILE: envFile }, true)) as Report;
		assert.deepEqual(report.process, { running: true, pid: process.pid });
		assert.deepEqual(report.model, { name: "hive/deepseek-ai/DeepSeek-V4.1-Flash-1017", from: "default" });
		assert.deepEqual(report.outage, { cause: "usage_limit", startedAt: STARTED, resumeAt: RESUME });
		assert.deepEqual(
			[...report.logins].sort((a, b) => a.provider.localeCompare(b.provider)),
			[
				{ provider: "openai", type: "api_key", expiresAt: null },
				{ provider: "openai-codex", type: "oauth", expiresAt: EXPIRES },
			],
		);
		assert.deepEqual(report.spool, [
			{ source: "board", status: "done", count: 1 },
			{ source: "board", status: "failed", count: 1 },
			{ source: "main", status: "done", count: 2 },
			{ source: "main", status: "failed", count: 1 },
			{ source: "main", status: "pending", count: 1 },
		]);
		assert.deepEqual(report.failed.map((row) => row.key), ["tg-bad", "board-bad"]);
		assert.deepEqual(report.dead, ["tg-dead"]);
	} finally {
		rmSync(dir, { recursive: true, force: true });
	}
});

test("wd status reports a dead lock holder and no outage once the outage closes", async () => {
	const { dir, home } = seed();
	try {
		const spool = Spool.open(join(home, "spool.db"));
		clearOutage(spool);
		spool.close();
		const pid = deadPid();
		writeFileSync(join(home, "wd.lock"), String(pid));
		const report = JSON.parse(await status(home, {}, true)) as Report;
		assert.deepEqual(report.process, { running: false, pid });
		assert.equal(report.outage, null);
		const text = await status(home, {}, false);
		assert.match(text, new RegExp(`process: not running \\(stale lock, pid ${pid}\\)`));
		assert.match(text, /^outage: none$/m);
	} finally {
		rmSync(dir, { recursive: true, force: true });
	}
});

test("wd status text names the open outage's resume time and each login's provider and expiry", async () => {
	const { dir, home, envFile } = seed();
	try {
		const text = await status(home, { WD_ENV_FILE: envFile }, false);
		assert.match(text, /^outage: usage_limit since .+, expected back .+$/m);
		assert.match(text, /^ {2}openai-codex \(oauth\): (expires|expired) .+$/m);
		assert.match(text, /^ {2}openai \(api_key\): no expiry recorded$/m);
		assert.match(text, /^ {2}main pending: 1$/m);
		assert.match(text, /^outbox dead: 1\n {2}tg-dead$/m);
	} finally {
		rmSync(dir, { recursive: true, force: true });
	}
});

test("wd status output in both forms holds no synthetic token, key or chat id", async () => {
	const { dir, home, envFile } = seed();
	try {
		for (const json of [false, true]) {
			const out = await status(home, { WD_ENV_FILE: envFile }, json);
			for (const secret of SECRETS) assert.ok(!out.includes(secret), `${json ? "json" : "text"} output leaks a seeded secret`);
			assert.match(out, /\[redacted\]/);
		}
	} finally {
		rmSync(dir, { recursive: true, force: true });
	}
});

test("wd status leaves spool.db, auth.json, pi.sqlite and the lock byte-identical", async () => {
	const { dir, home, envFile } = seed();
	try {
		const before = bytes(home);
		await status(home, { WD_ENV_FILE: envFile }, false);
		await status(home, { WD_ENV_FILE: envFile }, true);
		assert.deepEqual(bytes(home), before);
		assert.deepEqual(readdirSync(home).filter((name) => !/-(shm|wal)$/.test(name)).sort(), PERSISTENT);
	} finally {
		rmSync(dir, { recursive: true, force: true });
	}
});

test("wd status works when the env file is named but absent", async () => {
	const { dir, home } = seed();
	try {
		const missing = join(dir, "no-such.env");
		const report = JSON.parse(await status(home, { WD_ENV_FILE: missing }, true)) as Report;
		assert.deepEqual(report.model, { name: DEFAULT_MODEL, from: "default" });
		assert.ok(!existsSync(missing));
	} finally {
		rmSync(dir, { recursive: true, force: true });
	}
});

test("the default model is hive/deepseek-ai/DeepSeek-V4.1-Flash-1017", () => {
	assert.equal(DEFAULT_MODEL, "hive/deepseek-ai/DeepSeek-V4.1-Flash-1017");
});

test("the prompt names only tools wd registers", () => {
	const tools = createWdTools({ call: async () => ({ text: "", isError: false }), originOf: () => "telegram", board: async () => ({}) });
	const toolNames = new Set(tools.map((tool) => tool.name));
	const parameterNames = new Set(
		tools.flatMap((tool) => Object.keys((tool.parameters as { properties?: Record<string, unknown> }).properties ?? {})),
	);
	const known = new Set([...toolNames, ...parameterNames, "run_id"]);
	for (const name of new Set(WD_PROMPT.match(/\b[a-z]+(?:_[a-z]+)+\b/g) ?? [])) assert.ok(known.has(name), `the prompt names ${name}, neither a wd tool nor one of its parameters`);
	for (const match of WD_PROMPT.matchAll(/\bthe (\w+) tool\b/g)) assert.ok(toolNames.has(match[1] as string), `the prompt names the ${match[1]} tool, which wd does not register`);
	for (const match of WD_PROMPT.matchAll(/\b(\w+_) tools\b/g)) assert.ok([...toolNames].some((name) => name.startsWith(match[1] as string)), `the prompt names ${match[1]} tools, a family wd does not register`);
});

test("the wd-outage-status delivery record exists and names wd status", () => {
	const path = join(PACKAGE_DIR, "..", "..", "docs", "history", "wd-outage-status", "delivery.md");
	assert.ok(existsSync(path));
	assert.match(readFileSync(path, "utf8"), /`wd status`/);
});
