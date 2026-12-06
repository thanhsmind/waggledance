import assert from "node:assert/strict";
import { existsSync, mkdtempSync, readdirSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { test } from "node:test";
import { runCli } from "../../src/agent.ts";
import { startWd } from "../../src/app.ts";
import { CHANGES_KEY, Memory } from "../../src/memory.ts";
import { Schedule, TIDY_NAME } from "../../src/schedule.ts";
import { Spool } from "../../src/spool.ts";
import { config, fakeModel, fakeTelegram, tempHome, timing, until } from "../support.ts";

const input = (name: string, over: Record<string, string> = {}) => ({ name, description: `about ${name}`, body: "b", source: "wd", ...over });

function prepare(changes: number): string {
	const home = tempHome();
	const spool = Spool.open(join(home, "spool.db"));
	const schedule = Schedule.open(join(home, "spool.db"));
	schedule.seedLook(Date.now(), spool);
	schedule.seedTidy(Date.now(), spool);
	schedule.removeRoutine("look");
	spool.setMeta(CHANGES_KEY, String(changes));
	schedule.close();
	spool.close();
	const db = new DatabaseSync(join(home, "spool.db"));
	db.prepare("UPDATE routines SET next_at = ? WHERE name = ?").run(Date.now() - 1000, TIDY_NAME);
	db.close();
	return home;
}

function tidyRows(home: string): { key: string; status: string }[] {
	const db = new DatabaseSync(join(home, "spool.db"), { readOnly: true });
	try {
		return db.prepare("SELECT key, status FROM spool WHERE key LIKE 'routine-memory-tidy-%'").all() as { key: string; status: string }[];
	} finally {
		db.close();
	}
}

function counter(home: string): string | undefined {
	const spool = Spool.open(join(home, "spool.db"));
	try {
		return spool.meta(CHANGES_KEY);
	} finally {
		spool.close();
	}
}

async function runWhile(home: string, replies: string[], until_: () => boolean, what: string) {
	const telegram = await fakeTelegram([]);
	const { models } = fakeModel(replies);
	const wd = await startWd({ config: config(home, telegram.api), models, log: () => {}, fetch, timing });
	try {
		await until(until_, what);
	} finally {
		await wd.stop();
		await telegram.close();
	}
}

test("a due memory-tidy below 5 changes inserts no row and moves on", async () => {
	const home = prepare(4);
	await runWhile(home, ["x"], () => movedOn(home), "the routine to move on");
	assert.deepEqual(tidyRows(home), []);
	assert.equal(counter(home), "4");
});

test("a due memory-tidy at 5 changes inserts one row and resets the counter", async () => {
	const home = prepare(5);
	await runWhile(home, ["đã dọn một ghi nhớ"], () => tidyRows(home)[0]?.status === "done", "the tidy row to finish");
	assert.equal(tidyRows(home).length, 1);
	assert.equal(counter(home), "0");
});

function movedOn(home: string): boolean {
	const db = new DatabaseSync(join(home, "spool.db"), { readOnly: true });
	try {
		const row = db.prepare("SELECT next_at FROM routines WHERE name = ?").get(TIDY_NAME) as { next_at: number };
		return row.next_at > Date.now();
	} finally {
		db.close();
	}
}

function scratch(): string {
	const dir = mkdtempSync(join(tmpdir(), "wd-memcli-"));
	const home = join(dir, "wd");
	const memory = new Memory(home, undefined as never);
	memory.save(input("alpha", { description: "alpha one" }), Date.now(), false);
	memory.save(input("old", { expires: "2000-01-01" }), Date.now(), false);
	return home;
}

const cli = (home: string, ...argv: string[]) => runCli(["memory", ...argv], async () => "", { env: { WD_HOME: home } });

test("wd memory list, show and forget work without creating pi.sqlite or spool.db", async () => {
	const home = scratch();
	try {
		const list = JSON.parse((await cli(home, "list")).stdout) as { name: string; expired: boolean; expires: string | null }[];
		assert.deepEqual(list.map((row) => [row.name, row.expired, row.expires]).sort(), [["alpha", false, null], ["old", true, "2000-01-01"]]);
		const shown = JSON.parse((await cli(home, "show", "alpha")).stdout) as { body: string; description: string };
		assert.equal(shown.body, "b");
		assert.equal(shown.description, "alpha one");
		const gone = await cli(home, "forget", "old");
		assert.equal(gone.code, 0);
		const again = await cli(home, "forget", "old");
		assert.notEqual(again.code, 0);
		assert.notEqual((await cli(home, "show", "old")).code, 0);
		assert.deepEqual(readdirSync(home).sort(), ["memory"]);
		assert.equal(existsSync(join(home, "pi.sqlite")) || existsSync(join(home, "spool.db")), false);
	} finally {
		rmSync(join(home, ".."), { recursive: true, force: true });
	}
});

test("wd memory forget leaves the change counter alone", async () => {
	const home = scratch();
	try {
		const spool = Spool.open(join(home, "spool.db"));
		spool.setMeta(CHANGES_KEY, "3");
		spool.close();
		await cli(home, "forget", "alpha");
		assert.equal(counter(home), "3");
	} finally {
		rmSync(join(home, ".."), { recursive: true, force: true });
	}
});

test("wd memory in a home with no memory folder lists nothing and creates nothing", async () => {
	const dir = mkdtempSync(join(tmpdir(), "wd-memcli-"));
	try {
		const home = join(dir, "wd");
		assert.equal((await cli(home, "list")).stdout, "[]\n");
		assert.notEqual((await cli(home, "forget", "x")).code, 0);
		assert.equal(existsSync(home), false);
		assert.notEqual((await cli(home, "bogus")).code, 0);
	} finally {
		rmSync(dir, { recursive: true, force: true });
	}
});

test("wd status shows memory count, expired count, changes and the last tidy answer", async () => {
	const home = scratch();
	try {
		const spool = Spool.open(join(home, "spool.db"));
		spool.setMeta(CHANGES_KEY, "2");
		spool.insert({ key: "routine-memory-tidy-1", source: "schedule", text: "t", deliver: false, conversation: "ops" });
		for (const row of spool.runnable()) spool.finish(row.seq, "done", "đã xoá 1 ghi nhớ hết hạn");
		spool.close();
		const text = (await runCli(["status"], async () => "", { env: { WD_HOME: home } })).stdout;
		assert.match(text, /memory: 2 memories, 1 expired, 2 changes since the last tidy/);
		assert.match(text, /last tidy: .*đã xoá 1 ghi nhớ hết hạn/);
		const json = JSON.parse((await runCli(["status", "--json"], async () => "", { env: { WD_HOME: home } })).stdout) as { memory: { count: number; expired: number; changes: number; tidy: { answer: string } } };
		assert.deepEqual([json.memory.count, json.memory.expired, json.memory.changes, json.memory.tidy.answer], [2, 1, 2, "đã xoá 1 ghi nhớ hết hạn"]);
	} finally {
		rmSync(join(home, ".."), { recursive: true, force: true });
	}
});
