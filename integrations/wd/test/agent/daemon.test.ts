import assert from "node:assert/strict";
import { type ChildProcess, execFileSync, spawn } from "node:child_process";
import { accessSync, appendFileSync, constants, realpathSync, writeFileSync } from "node:fs";
import { delimiter, join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { test } from "node:test";
import { spawnWaggledance } from "../../src/tools/mcp.ts";
import { API_KEY, envFile, fakeTelegram, OWNER, spawnTs, TOKEN, until, withSpool } from "../support.ts";
import { openScratch, PROJECT } from "../tools/scratch.ts";
import { CLI } from "./wake.ts";

function waggledanceOnPath(): string {
	const named = process.env.WAGGLEDANCE_BIN;
	const candidates = named !== undefined && named !== "" ? [named] : (process.env.PATH ?? "").split(delimiter).map((dir) => join(dir, "waggledance"));
	const found = candidates.find((path) => {
		try {
			accessSync(path, constants.X_OK);
			return true;
		} catch {
			return false;
		}
	});
	assert.ok(found !== undefined, "the real waggledance binary is on PATH or named by WAGGLEDANCE_BIN");
	return realpathSync(found);
}

type InboxRow = { seq: number; corr: string; kind: string; acked_at: string | null; attempts: number; dead_at: string | null };

const millis = (rfc3339: string) => Date.parse(rfc3339.replace(/(\.\d{3})\d+/, "$1"));

function stopChild(child: ChildProcess): Promise<void> {
	if (child.exitCode !== null || child.signalCode !== null) return Promise.resolve();
	return new Promise((resolve) => {
		const force = setTimeout(() => child.kill("SIGKILL"), 10_000);
		child.once("exit", () => {
			clearTimeout(force);
			resolve();
		});
		child.kill("SIGTERM");
	});
}

test("the real waggledance daemon wakes wd agent for an inbox row and acks it only after wd's run ends", { timeout: 120_000 }, async () => {
	const binary = waggledanceOnPath();
	const realHome = process.env.HOME;
	const scratch = openScratch();
	assert.notEqual(scratch.home, realHome);
	assert.ok(!binary.startsWith(scratch.root), "the daemon is the real binary, not the scratch spy");

	const wdHome = scratch.wdHome("daemon");
	const release = join(scratch.root, "release");
	appendFileSync(
		join(scratch.home, ".waggledance", "config.toml"),
		`[openclaw]\nagent_id = "wd"\ntelegram_to = "${OWNER}"\ncli = "${process.execPath} --experimental-strip-types --no-warnings ${CLI}"\n`,
	);

	const corr = "t-d00e01";
	const handoff = await spawnWaggledance(
		"waggledance_dispatch",
		{ project: PROJECT, task: "viết README cho throwaway", leader: true, request_id: corr },
		{ WAGGLEDANCE_CALLER: "wd", WAGGLEDANCE_ORIGIN: "telegram" },
	);
	assert.equal(handoff.isError, false, handoff.text);
	assert.equal(scratch.taskOrigin(corr), "telegram");

	const registry = join(scratch.home, ".waggledance", "registry.db");
	const inbox = (): InboxRow[] => {
		const db = new DatabaseSync(registry, { readOnly: true });
		try {
			return db.prepare("select seq, corr, kind, acked_at, attempts, dead_at from inbox where recipient = 'wd' order by seq").all() as InboxRow[];
		} finally {
			db.close();
		}
	};

	const telegram = await fakeTelegram([]);
	const unit = spawnTs(join(import.meta.dirname, "fixtures", "held-unit.ts"), [], {
		WD_ENV_FILE: envFile([`WD_TELEGRAM_TOKEN=${TOKEN}`, `WD_OWNER_CHAT_ID=${OWNER}`, `OPENAI_API_KEY=${API_KEY}`]),
		WD_HOME: wdHome,
		WD_TELEGRAM_API: telegram.api,
		WD_TEST_RELEASE: release,
		WD_TEST_REPLY: "Done: README đã viết",
	});
	const daemonLog: string[] = [];
	const daemon = spawn(binary, ["serve"], {
		cwd: scratch.root,
		env: { ...process.env, WD_HOME: wdHome },
		stdio: ["ignore", "pipe", "pipe"],
	});
	daemon.stdout.on("data", (chunk) => daemonLog.push(String(chunk)));
	daemon.stderr.on("data", (chunk) => daemonLog.push(String(chunk)));
	const context = () => `daemon:\n${daemonLog.join("")}\nunit:\n${unit.stdout.join("\n")}\n${unit.stderr.join("\n")}`;

	try {
		await until(() => unit.stdout.includes("started"), "the wd unit to start", 20_000);
		execFileSync(binary, ["mail", "send", "--to", "wd", "--corr", corr, "--kind", "result"], {
			env: process.env,
			input: "Done: README đã viết\nProof: cat README.md\nLeft: không còn gì\nWhere: throwaway/README.md\n",
			stdio: ["pipe", "pipe", "pipe"],
		});
		const [mailed] = inbox();
		assert.ok(mailed !== undefined, "the mail is in the wd inbox");
		assert.equal(mailed.acked_at, null);

		await until(
			() => unit.stdout.some((line) => line.startsWith("model-called")) || inbox()[0]?.acked_at != null,
			`the daemon's wake to reach wd's model\n${context()}`,
			30_000,
		);
		assert.equal(inbox()[0]?.acked_at, null, "the daemon acked the inbox row before wd's run started");
		const [row] = withSpool(wdHome, (spool) => spool.runnable());
		assert.ok(row !== undefined, "the wake put one row in the wd spool");
		assert.equal(row.status, "running");
		assert.equal(row.source, "wake");
		assert.equal(row.deliver, true);
		assert.ok(row.key.startsWith(`inbox-${mailed.seq}-`), row.key);
		assert.ok(row.text.includes(`[waggledance#${corr} #${mailed.seq}] ${PROJECT} — kết quả:`), row.text);

		await new Promise((resolve) => setTimeout(resolve, 5_000));
		const held = inbox()[0];
		assert.deepEqual([held?.acked_at, held?.attempts, held?.dead_at], [null, 0, null], "no ack while wd's run is still going");

		writeFileSync(release, "");
		await until(() => inbox()[0]?.acked_at != null, `the daemon to ack the inbox row\n${context()}`, 30_000);
		const releasedAt = Number(unit.stdout.find((line) => line.startsWith("model-released"))?.split(" ")[1]);
		const acked = inbox()[0] as InboxRow;
		assert.ok(millis(acked.acked_at as string) >= releasedAt, `acked at ${acked.acked_at}, run released at ${new Date(releasedAt).toISOString()}`);
		assert.deepEqual([acked.attempts, acked.dead_at], [0, null]);
		assert.equal(withSpool(wdHome, (spool) => spool.get(row.key)?.status), "done");
		await until(() => telegram.texts().length === 1, "the delivered report to reach Telegram");
		assert.deepEqual(telegram.texts(), ["Done: README đã viết"]);
		assert.equal(inbox().length, 1);
	} finally {
		writeFileSync(release, "");
		await stopChild(daemon);
		await stopChild(unit.child);
		await telegram.close();
	}
});
