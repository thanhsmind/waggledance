import assert from "node:assert/strict";
import { join } from "node:path";
import { test } from "node:test";
import { LOOK_CRON, LOOK_NAME, LOOK_NOTE, Schedule } from "../../src/schedule.ts";
import { Spool } from "../../src/spool.ts";
import { tempHome } from "../support.ts";

const HOUR = 3_600_000;

function stores() {
	const path = join(tempHome(), "spool.db");
	const spool = Spool.open(path);
	const schedule = Schedule.open(path);
	return {
		path,
		spool,
		schedule,
		close: () => {
			schedule.close();
			spool.close();
		},
	};
}

test("setRoutine refuses a bad name, both or neither of every and cron, and a bad cron with its field named", () => {
	const { schedule, close } = stores();
	try {
		const base = { note: "n", conversation: "ops" as const };
		const refused = (input: Parameters<Schedule["setRoutine"]>[0]) => {
			const result = schedule.setRoutine(input, 0);
			assert.equal(result.ok, false);
			return result.ok ? "" : result.error;
		};
		assert.match(refused({ ...base, name: "bad name", everyMs: HOUR }), /bad routine name/);
		assert.match(refused({ ...base, name: "x".repeat(65), everyMs: HOUR }), /bad routine name/);
		assert.match(refused({ ...base, name: "r", everyMs: HOUR, cron: "* * * * *" }), /exactly one of every and cron/);
		assert.match(refused({ ...base, name: "r" }), /exactly one of every and cron/);
		assert.match(refused({ ...base, name: "r", everyMs: 0 }), /more than 0/);
		assert.match(refused({ ...base, name: "r", cron: "0 25 * * *" }), /hour: 25 is out of range/);
		assert.match(refused({ ...base, name: "r", cron: "0 0 31 2 *" }), /never comes/);
		assert.deepEqual(schedule.listRoutines(), []);
	} finally {
		close();
	}
});

test("setting a taken routine name overwrites it and its next time", () => {
	const { schedule, close } = stores();
	try {
		const created = new Date(2027, 5, 1, 8).getTime();
		assert.ok(schedule.setRoutine({ name: "r", everyMs: 2 * HOUR, note: "old", conversation: "ops" }, created).ok);
		const later = new Date(2027, 5, 1, 13, 30).getTime();
		const result = schedule.setRoutine({ name: "r", cron: "0 8-20/3 * * *", note: "new", conversation: "owner" }, later);
		assert.ok(result.ok);
		const [only, ...rest] = schedule.listRoutines();
		assert.deepEqual(rest, []);
		assert.equal(only?.note, "new");
		assert.equal(only?.everyMs, null);
		assert.equal(only?.conversation, "owner");
		assert.equal(only?.nextAt, new Date(2027, 5, 1, 14).getTime());
	} finally {
		close();
	}
});

test("an every routine created 08:00 for 2h advances at 13:30 to 14:00", () => {
	const { schedule, close } = stores();
	try {
		const created = new Date(2027, 5, 1, 8).getTime();
		schedule.setRoutine({ name: "r", everyMs: 2 * HOUR, note: "n", conversation: "ops" }, created);
		assert.equal(schedule.listRoutines()[0]?.nextAt, new Date(2027, 5, 1, 10).getTime());
		schedule.advance("r", new Date(2027, 5, 1, 13, 30).getTime(), true);
		const routine = schedule.listRoutines()[0];
		assert.equal(routine?.nextAt, new Date(2027, 5, 1, 14).getTime());
		assert.equal(routine?.lastFiredAt, new Date(2027, 5, 1, 13, 30).getTime());
	} finally {
		close();
	}
});

test("a wake with a taken request id is stored once, and only a pending wake can be cancelled", () => {
	const { schedule, close } = stores();
	try {
		const wake = { dueAt: 5000, note: "n", conversation: "owner" as const, setBy: "wd" as const, requestId: "call-1" };
		const first = schedule.addWake(wake, 1000);
		const again = schedule.addWake({ ...wake, note: "other" }, 2000);
		assert.equal(again.id, first.id);
		assert.equal(again.note, "n");
		assert.equal(schedule.listWakes().length, 1);
		assert.deepEqual(schedule.due(4999).wakes, []);
		assert.deepEqual(schedule.due(5000).wakes.map((due) => due.id), [first.id]);
		schedule.markFired(first.id, 5000);
		assert.equal(schedule.cancelWake(first.id), false);
		assert.deepEqual(schedule.listWakes("fired").map((done) => done.firedAt), [5000]);
		const second = schedule.addWake({ ...wake, requestId: "call-2" }, 1000);
		assert.equal(schedule.cancelWake(second.id), true);
		assert.deepEqual(schedule.due(10_000).wakes, []);
	} finally {
		close();
	}
});

test("settle skips a routine time more than a minute past and keeps one less than a minute past", () => {
	const { schedule, close } = stores();
	try {
		const created = new Date(2027, 5, 1, 8).getTime();
		schedule.setRoutine({ name: "late", everyMs: HOUR, note: "n", conversation: "ops" }, created);
		schedule.setRoutine({ name: "fresh", everyMs: HOUR, note: "n", conversation: "ops" }, created + 30 * 60_000);
		const now = created + 90 * 60_000 + 30_000;
		schedule.settle(now);
		const byName = new Map(schedule.listRoutines().map((routine) => [routine.name, routine.nextAt]));
		assert.equal(byName.get("late"), created + 2 * HOUR);
		assert.equal(byName.get("fresh"), created + 90 * 60_000);
	} finally {
		close();
	}
});

test("look is seeded once, and a removed look is never added again", () => {
	const { spool, schedule, close } = stores();
	try {
		schedule.seedLook(Date.now(), spool);
		const look = schedule.listRoutines().find((routine) => routine.name === LOOK_NAME);
		assert.equal(look?.cron, LOOK_CRON);
		assert.equal(look?.conversation, "owner");
		assert.equal(look?.child, true);
		assert.ok(schedule.setRoutine({ name: LOOK_NAME, cron: LOOK_CRON, note: LOOK_NOTE, conversation: "owner", child: false }, Date.now()).ok);
		schedule.seedLook(Date.now(), spool);
		assert.equal(schedule.listRoutines().find((routine) => routine.name === LOOK_NAME)?.child, false);
		assert.equal(schedule.removeRoutine(LOOK_NAME), true);
		schedule.seedLook(Date.now(), spool);
		assert.deepEqual(schedule.listRoutines(), []);
	} finally {
		close();
	}
});
