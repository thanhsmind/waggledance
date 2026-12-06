import { fauxAssistantMessage } from "@earendil-works/pi-ai/providers/faux";
import type { TranscriptContext } from "@earendil-works/pi-ai";
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { test } from "node:test";
import { startWd } from "../../src/app.ts";
import { CHANGES_KEY, Memory } from "../../src/memory.ts";
import { LOOK_NAME, Schedule, TIDY_NAME, TIDY_NOTE } from "../../src/schedule.ts";
import { Spool } from "../../src/spool.ts";
import { runWd } from "../agent/wake.ts";
import { config, fakeModel, fakeTelegram, lastUserText, tempHome, timing, until, withSpool } from "../support.ts";

function memorySection(transcript: TranscriptContext): string {
	let section = "";
	for (const entry of transcript.messages) {
		if (entry.role === "system" && entry.sections !== undefined && "memory" in entry.sections) section = entry.sections.memory ?? "";
	}
	return section;
}

function dueTidy(changes: number): string {
	const home = tempHome();
	withSpool(home, (spool) => {
		const schedule = Schedule.open(join(home, "spool.db"));
		schedule.seedLook(Date.now(), spool);
		schedule.seedTidy(Date.now(), spool);
		schedule.removeRoutine(LOOK_NAME);
		schedule.close();
		new Memory(home, spool).save({ name: "alpha", description: "An owns alpha", body: "b", source: "owner" }, Date.now(), false);
		spool.setMeta(CHANGES_KEY, String(changes));
	});
	const db = new DatabaseSync(join(home, "spool.db"));
	db.prepare("UPDATE routines SET next_at = ? WHERE name = ?").run(Date.now() - 1000, TIDY_NAME);
	db.close();
	return home;
}

type TidyRow = { key: string; conversation: string; deliver: number; status: string; text: string };

function tidyRow(home: string): TidyRow | undefined {
	const db = new DatabaseSync(join(home, "spool.db"), { readOnly: true });
	try {
		return db.prepare("SELECT key, conversation, deliver, status, text FROM spool WHERE key LIKE 'routine-memory-tidy-%'").get() as TidyRow | undefined;
	} finally {
		db.close();
	}
}

test("a due memory-tidy at 5 changes runs in ops and the model's tidy request carries the memory section", async () => {
	const home = dueTidy(5);
	const seen: { text: string; section: string }[] = [];
	const telegram = await fakeTelegram([]);
	const { models } = fakeModel([
		(transcript) => {
			seen.push({ text: lastUserText(transcript), section: memorySection(transcript) });
			return fauxAssistantMessage("đã dọn");
		},
	]);
	const wd = await startWd({ config: config(home, telegram.api), models, log: () => {}, fetch, timing });
	try {
		await until(() => tidyRow(home)?.status === "done", "the tidy row to finish");
	} finally {
		await wd.stop();
		await telegram.close();
	}
	const row = tidyRow(home);
	assert.deepEqual([row?.conversation, row?.deliver], ["ops", 0]);
	assert.equal(seen.length, 1);
	assert.equal(seen[0]?.text, row?.text);
	assert.match(seen[0]?.text ?? "", new RegExp(`^\\[lịch: routine ${TIDY_NAME}, `));
	assert.ok(seen[0]?.text.endsWith(TIDY_NOTE));
	assert.match(seen[0]?.section ?? "", /^memory: 1 memories, .*; 0 expired; /m);
	assert.match(seen[0]?.section ?? "", /^- alpha: An owns alpha \[owner\]$/m);
	assert.equal(withSpool(home, (spool) => spool.meta(CHANGES_KEY)), "0");
	assert.deepEqual(telegram.texts(), []);
});

function bytes(home: string): string {
	return readdirSync(home)
		.filter((name) => !/-(shm|wal)$/.test(name) && name !== "memory")
		.sort()
		.map((name) => `${name}:${createHash("sha256").update(readFileSync(join(home, name))).digest("hex")}`)
		.join("|");
}

test("wd status, wd status --json and wd memory list through the binary show the memory lines and leave spool.db byte-identical", async () => {
	const home = tempHome();
	withSpool(home, (spool) => {
		const memory = new Memory(home, spool);
		memory.save({ name: "alpha", description: "a", body: "b", source: "wd" }, Date.now(), false);
		memory.save({ name: "old", description: "o", body: "b", source: "wd", expires: "2000-01-01" }, Date.now(), false);
		spool.setMeta(CHANGES_KEY, "3");
	});
	const before = bytes(home);
	const text = await runWd(["status"], { WD_HOME: home });
	const json = await runWd(["status", "--json"], { WD_HOME: home });
	const list = await runWd(["memory", "list"], { WD_HOME: home });
	assert.equal(bytes(home), before);
	assert.ok(!existsSync(join(home, "pi.sqlite")));
	assert.equal(text.code, 0, text.stdout + text.stderr);
	assert.match(text.stdout, /^memory: 2 memories, 1 expired, 3 changes since the last tidy$/m);
	assert.equal(json.code, 0, json.stdout + json.stderr);
	const report = JSON.parse(json.stdout) as { memory: { count: number; expired: number; changes: number } };
	assert.deepEqual([report.memory.count, report.memory.expired, report.memory.changes], [2, 1, 3]);
	assert.equal(list.code, 0, list.stdout + list.stderr);
	assert.deepEqual((JSON.parse(list.stdout) as { name: string }[]).map((entry) => entry.name).sort(), ["alpha", "old"]);
});
