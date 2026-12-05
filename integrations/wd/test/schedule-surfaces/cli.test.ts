import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { existsSync, mkdtempSync, readdirSync, readFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { localTime } from "../../src/outage.ts";
import { Schedule } from "../../src/schedule.ts";
import { Spool } from "../../src/spool.ts";
import type { ScheduleReport } from "../../src/status.ts";
import { lastJson, runWd } from "../agent/wake.ts";

const HOUR = 3_600_000;

function scratchHome(): string {
	return join(mkdtempSync(join(tmpdir(), "wd-surfaces-")), "wd");
}

async function wd(home: string, args: string[]) {
	const exit = await runWd(args, { WD_HOME: home });
	return { code: exit.code, json: lastJson(exit.stdout), stdout: exit.stdout, stderr: exit.stderr };
}

test("wd wake and wd routine add, list and remove print JSON, write the schedule and never create pi.sqlite", async () => {
	const home = scratchHome();
	const before = Date.now();
	const wake = await wd(home, ["wake", "--note", "gọi lại", "--in", "2h"]);
	assert.equal(wake.code, 0, wake.stdout + wake.stderr);
	const woken = wake.json.wake as Record<string, unknown>;
	assert.equal(wake.json.status, "ok");
	assert.deepEqual([woken.note, woken.conversation, woken.setBy], ["gọi lại", "ops", "cli"]);
	assert.ok((woken.dueAt as number) >= before + 2 * HOUR && (woken.dueAt as number) <= Date.now() + 2 * HOUR);

	const added = await wd(home, ["routine", "add", "sang", "--note", "xem bảng", "--cron", "0 9 * * *", "--conversation", "owner"]);
	assert.equal(added.code, 0, added.stdout);
	const routine = added.json.routine as Record<string, unknown>;
	assert.deepEqual([routine.name, routine.cron, routine.conversation], ["sang", "0 9 * * *", "owner"]);
	const replaced = await wd(home, ["routine", "add", "sang", "--note", "xem lại", "--every", "30m"]);
	assert.equal(replaced.code, 0, replaced.stdout);

	const listed = await wd(home, ["routine", "list"]);
	assert.equal(listed.code, 0);
	assert.deepEqual(
		(listed.json.routines as Record<string, unknown>[]).map((routine) => [routine.name, routine.note, routine.everyMs, routine.conversation]),
		[["sang", "xem lại", 30 * 60_000, "ops"]],
	);

	const removed = await wd(home, ["routine", "remove", "sang"]);
	assert.deepEqual([removed.code, removed.json], [0, { status: "ok", removed: "sang" }]);
	assert.deepEqual((await wd(home, ["routine", "list"])).json, { status: "ok", routines: [] });

	const schedule = Schedule.openReadOnly(join(home, "spool.db"));
	try {
		assert.deepEqual(
			schedule.listWakes().map((entry) => [entry.id, entry.note, entry.setBy]),
			[[woken.id, "gọi lại", "cli"]],
		);
	} finally {
		schedule.close();
	}
	assert.ok(!existsSync(join(home, "pi.sqlite")));
});

test("wd wake and wd routine exit non-zero with a JSON error on bad input, store nothing and never create pi.sqlite", async () => {
	const home = scratchHome();
	const bad: [string[], RegExp][] = [
		[["wake", "--note", "x"], /exactly one of at and in/],
		[["wake", "--note", "x", "--in", "1h", "--at", "2099-01-01 08:00"], /exactly one of at and in/],
		[["wake", "--note", "x", "--at", "2020-01-01 08:00"], /not in the future/],
		[["wake", "--in", "1h"], /--note is required/],
		[["wake", "--note", "x", "--in", "1h", "--conversation", "team"], /--conversation must be one of owner, ops/],
		[["routine", "add", "r", "--note", "x", "--cron", "0 9 * *"], /bad cron expression "0 9 \* \*": .*5 fields/],
		[["routine", "add", "r", "--note", "x", "--cron", "0 9 * * 9"], /day-of-week: 9 is out of range/],
		[["routine", "add", "r", "--note", "x"], /exactly one of every and cron/],
		[["routine", "add", "r", "--note", "x", "--every", "often"], /bad every "often"/],
		[["routine", "add", "--note", "x", "--every", "1h"], /routine add takes one name/],
		[["routine", "remove", "none"], /no routine named "none"/],
		[["routine", "rename"], /routine needs add, list or remove/],
	];
	for (const [args, error] of bad) {
		const result = await wd(home, args);
		assert.notEqual(result.code, 0, args.join(" "));
		assert.equal(result.json.status, "error", args.join(" "));
		assert.match(result.json.error as string, error, args.join(" "));
	}
	if (existsSync(join(home, "spool.db"))) {
		const schedule = Schedule.openReadOnly(join(home, "spool.db"));
		try {
			assert.deepEqual([schedule.listWakes(), schedule.listRoutines()], [[], []]);
		} finally {
			schedule.close();
		}
	}
	assert.ok(!existsSync(join(home, "pi.sqlite")));
});

function bytes(home: string): string {
	return readdirSync(home)
		.filter((name) => !/-(shm|wal)$/.test(name))
		.sort()
		.map((name) => `${name}:${createHash("sha256").update(readFileSync(join(home, name))).digest("hex")}`)
		.join("|");
}

test("wd status and wd status --json show the schedule counts and the next due entry and leave spool.db byte-identical", async () => {
	const home = scratchHome();
	const now = Date.now();
	await wd(home, ["routine", "add", "xa", "--note", "x", "--every", "1d"]);
	Spool.open(join(home, "spool.db")).close();
	const schedule = Schedule.open(join(home, "spool.db"));
	const soon = schedule.addWake({ dueAt: now + HOUR, note: "sớm", conversation: "owner", setBy: "owner" }, now);
	schedule.addWake({ dueAt: now + 5 * HOUR, note: "muộn", conversation: "ops", setBy: "cli" }, now);
	const cancelled = schedule.addWake({ dueAt: now + 60_000, note: "huỷ", conversation: "ops", setBy: "cli" }, now);
	schedule.cancelWake(cancelled.id);
	schedule.close();

	const before = bytes(home);
	const text = await runWd(["status"], { WD_HOME: home });
	const json = await runWd(["status", "--json"], { WD_HOME: home });
	assert.equal(bytes(home), before);
	assert.ok(!existsSync(join(home, "pi.sqlite")));

	assert.equal(text.code, 0, text.stdout + text.stderr);
	assert.match(text.stdout, /^schedule: 2 wakes, 1 routine$/m);
	assert.match(text.stdout, new RegExp(`^  next: wake ${soon.id} at ${localTime(soon.dueAt, Date.now()).replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}$`, "m"));
	assert.equal(json.code, 0, json.stdout + json.stderr);
	assert.deepEqual((JSON.parse(json.stdout) as { schedule: ScheduleReport }).schedule, {
		wakes: 2,
		routines: 1,
		next: { at: soon.dueAt, entry: `wake ${soon.id}` },
	});
});

test("wd status in a home with no schedule entries says none next", async () => {
	const home = scratchHome();
	await wd(home, ["routine", "add", "tam", "--note", "x", "--every", "1h"]);
	await wd(home, ["routine", "remove", "tam"]);
	const text = await runWd(["status"], { WD_HOME: home });
	assert.equal(text.code, 0, text.stdout + text.stderr);
	assert.match(text.stdout, /^schedule: 0 wakes, 0 routines\n  next: none$/m);
	const json = JSON.parse((await runWd(["status", "--json"], { WD_HOME: home })).stdout) as { schedule: ScheduleReport };
	assert.deepEqual(json.schedule, { wakes: 0, routines: 0, next: null });
});
