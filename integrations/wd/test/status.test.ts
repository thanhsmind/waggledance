import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { DatabaseSync } from "node:sqlite";
import { runCli } from "../src/agent.ts";
import { DEFAULT_MODEL } from "../src/config.ts";
import { writeOutage } from "../src/outage.ts";
import { Spool } from "../src/spool.ts";
import { TOKEN, OWNER, API_KEY } from "./support.ts";

const ACCESS = "access-secret-aaaaaaaa";
const REFRESH = "refresh-secret-bbbbbbbb";

function seeded(): { home: string; envFile: string } {
	const dir = mkdtempSync(join(tmpdir(), "wd-status-"));
	const home = join(dir, "wd");
	mkdirSync(home);
	const spool = Spool.open(join(home, "spool.db"));
	spool.insert({ key: "tg-1", source: "main", text: "a", deliver: true, conversation: "owner" });
	spool.insert({ key: "tg-2", source: "main", text: "b", deliver: true, conversation: "owner" });
	spool.insert({ key: "board-1", source: "board", text: "c", deliver: false, conversation: "ops" });
	for (let at = 1; at <= 7; at++) spool.insert({ key: `bad-${at}`, source: "main", text: "x", deliver: false, conversation: "ops" });
	for (const row of spool.runnable()) {
		if (row.key === "tg-1") spool.finish(row.seq, "done", "ok");
		if (row.key === "tg-2") {
			spool.finish(row.seq, "done", "ok");
			spool.setDelivered(row.seq, 2);
		}
		if (row.key.startsWith("bad-")) spool.finish(row.seq, "failed", `boom ${TOKEN} chat ${OWNER === "42" ? "chat-42-x" : ""} ${row.key}`);
	}
	writeOutage(spool, { cause: "usage_limit", startedAt: Date.now() - 60_000, resumeAt: Date.now() + 3_600_000, notified: true, closed: false });
	spool.close();
	writeFileSync(join(home, "auth.json"), JSON.stringify({ "openai-codex": { type: "oauth", access: ACCESS, refresh: REFRESH, expires: Date.now() + 86_400_000 } }), { mode: 0o600 });
	writeFileSync(join(home, "wd.lock"), String(process.pid));
	const envFile = join(dir, "wd.env");
	writeFileSync(envFile, `WD_TELEGRAM_TOKEN=${TOKEN}\nWD_OWNER_CHAT_ID=chat-42-x\nOPENAI_API_KEY=${API_KEY}\nWD_MODEL=openai/from-file\n`);
	return { home, envFile };
}

function snapshot(home: string): string {
	return readdirSync(home)
		.filter((name) => !/-(shm|wal)$/.test(name))
		.sort()
		.map((name) => `${name}:${readFileSync(join(home, name)).toString("base64")}`)
		.join("|");
}

test("wd status reports process, model, outage, logins, spool and dead sends without a secret", async () => {
	const { home, envFile } = seeded();
	try {
		const result = await runCli(["status"], async () => "", { env: { WD_HOME: home, WD_ENV_FILE: envFile } });
		assert.equal(result.code, 0);
		const text = result.stdout;
		assert.match(text, new RegExp(`process: running \\(pid ${process.pid}\\)`));
		assert.match(text, /model: openai\/from-file \(env file\)/);
		assert.match(text, /outage: usage_limit since .*expected back/);
		assert.match(text, /openai-codex \(oauth\): expires/);
		assert.match(text, /main done: 2/);
		assert.match(text, /main failed: 7/);
		assert.match(text, /board pending: 1/);
		assert.equal(text.split("\n").filter((line) => /^ {2}bad-\d+:/.test(line)).length, 5);
		assert.match(text, /bad-7: boom \[redacted\] chat \[redacted\] bad-7/);
		assert.doesNotMatch(text, /bad-1:/);
		assert.match(text, /outbox dead: 1\n {2}tg-2/);
		for (const secret of [ACCESS, REFRESH, TOKEN, API_KEY, "chat-42-x"]) assert.ok(!text.includes(secret), "no secret in the report");
		const json = await runCli(["status", "--json"], async () => "", { env: { WD_HOME: home, WD_MODEL: "env/wins", WD_ENV_FILE: envFile } });
		const parsed = JSON.parse(json.stdout) as { model: { name: string; from: string }; failed: unknown[]; dead: string[] };
		assert.deepEqual(parsed.model, { name: "env/wins", from: "environment" });
		assert.equal(parsed.failed.length, 5);
		assert.deepEqual(parsed.dead, ["tg-2"]);
		for (const secret of [ACCESS, REFRESH, TOKEN, API_KEY, "chat-42-x"]) assert.ok(!json.stdout.includes(secret), "no secret in the json");
	} finally {
		rmSync(join(home, ".."), { recursive: true, force: true });
	}
});

test("wd status writes nothing and never creates pi.sqlite", async () => {
	const { home } = seeded();
	try {
		const before = snapshot(home);
		await runCli(["status"], async () => "", { env: { WD_HOME: home } });
		assert.equal(snapshot(home), before);
		assert.ok(!readdirSync(home).includes("pi.sqlite"));
		const db = new DatabaseSync(join(home, "spool.db"), { readOnly: true });
		assert.throws(() => db.exec("INSERT INTO meta (name, value) VALUES ('x', 'y')"), /readonly/i);
		db.close();
	} finally {
		rmSync(join(home, ".."), { recursive: true, force: true });
	}
});

test("wd status shows the default model, no outage and a stale lock", async () => {
	const { home } = seeded();
	try {
		const spool = Spool.open(join(home, "spool.db"));
		spool.deleteMeta("outage");
		spool.close();
		writeFileSync(join(home, "wd.lock"), "999999999");
		const result = await runCli(["status"], async () => "", { env: { WD_HOME: home } });
		assert.match(result.stdout, new RegExp(`model: ${DEFAULT_MODEL.replace(".", "\\.")} \\(default\\)`));
		assert.match(result.stdout, /outage: none/);
		assert.match(result.stdout, /process: not running \(stale lock, pid 999999999\)/);
	} finally {
		rmSync(join(home, ".."), { recursive: true, force: true });
	}
});

test("wd status in a home with no spool fails and creates nothing", async () => {
	const dir = mkdtempSync(join(tmpdir(), "wd-status-"));
	try {
		const result = await runCli(["status"], async () => "", { env: { WD_HOME: join(dir, "none") } });
		assert.equal(result.code, 1);
		assert.match((JSON.parse(result.stdout) as { error: string }).error, /no wd state/);
		assert.deepEqual(readdirSync(dir), []);
	} finally {
		rmSync(dir, { recursive: true, force: true });
	}
});
