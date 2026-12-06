import assert from "node:assert/strict";
import { test } from "node:test";
import { pause } from "../outage/support.ts";
import { LOOK_NAME, LOOK_NOTE, TIDY_NAME } from "../../src/schedule.ts";
import { tempHome, until, withSpool } from "../support.ts";
import { gate, held, type Request, rows } from "../children/brain.ts";
import { HOUR, makeDue, nextAt, quietHome, running, withChildren, withSchedule } from "./support.ts";

function childRoutine(home: string, name: string, conversation: "owner" | "ops" = "ops"): void {
	withSchedule(home, (schedule) => {
		const set = schedule.setRoutine({ name, everyMs: HOUR, note: "xem runs lỗi", conversation, child: true }, Date.now());
		assert.ok(set.ok);
	});
	makeDue(home, name);
}

const childRun = (request: Request) => /^\[con \d+ của wd/.test(request.first);
const childOf = (home: string, id: number) => withChildren(home, (children) => children.get(id));
const childCount = (home: string) => withChildren(home, (children) => children.list().length);

test("a due child-mode routine in ops starts one child and inserts no ops row, its next time is skipped while that child works, and the child's answer reports into ops undelivered", async () => {
	const home = quietHome();
	childRoutine(home, "soi");
	const release = gate();
	const wd = await running(home, (request) => (childRun(request) ? held(request.signal, release.opened).then(() => "run r-1 failed") : "đã ghi"));
	try {
		await until(() => withSpool(home, (spool) => spool.get("child-1-brief")?.status) === "running", "the routine child to run its brief");
		const child = childOf(home, 1);
		assert.deepEqual([child?.parent, child?.routine, child?.status], ["ops", "soi", "working"]);
		assert.match(child?.brief ?? "", /^\[lịch: routine soi, hẹn [^\]]+\]\nxem runs lỗi$/);
		assert.deepEqual(rows(home, "ops"), []);
		assert.deepEqual(rows(home).filter((row) => row.key.startsWith("routine-soi")), []);

		makeDue(home, "soi");
		await until(() => nextAt(home, "soi") > Date.now(), "the busy routine to be skipped forward");
		await pause(200);
		assert.equal(childCount(home), 1);
		assert.deepEqual(rows(home, "ops"), []);

		release.open();
		await until(() => rows(home, "ops")[0]?.status === "done", "the report row in ops to settle");
		assert.deepEqual(
			rows(home, "ops").map((row) => [row.source, row.text, row.deliver, row.result]),
			[["child", "[con 1 xong]\nrun r-1 failed", 0, "đã ghi"]],
		);
		assert.equal(childOf(home, 1)?.status, "done");
		assert.deepEqual(wd.telegram.texts(), []);
	} finally {
		release.open();
		await wd.stop();
	}
});

test("a child-mode routine whose child answers [im lặng] leaves ops with no new row", async () => {
	const home = quietHome();
	childRoutine(home, "lang");
	const wd = await running(home, (request) => (childRun(request) ? "[im lặng]" : "không được gọi"));
	try {
		await until(() => childOf(home, 1)?.status === "done", "the quiet child to finish");
		await pause(300);
		assert.deepEqual(rows(home, "ops"), []);
		assert.equal(childOf(home, 1)?.routine, "lang");
		assert.equal(wd.requests.filter((request) => !childRun(request)).length, 0);
		assert.deepEqual(wd.telegram.texts(), []);
	} finally {
		await wd.stop();
	}
});

test("a child-mode routine refused by the cap leaves one skip row in its conversation and none on the next refused time", async () => {
	const home = quietHome();
	withChildren(home, (children) => {
		for (let index = 1; index <= 5; index++) {
			assert.ok(children.startChild({ startKey: `full-${index}`, parent: "owner", brief: `đọc ${index}` }, Date.now()).ok);
		}
	});
	withSpool(home, (spool) => {
		for (let index = 1; index <= 5; index++) spool.finish(spool.get(`child-${index}-brief`)?.seq ?? 0, "done", "đang đọc");
	});
	childRoutine(home, "day");
	const wd = await running(home, (request) => (childRun(request) ? "không được gọi" : "biết rồi"));
	try {
		await until(() => rows(home, "ops")[0]?.status === "done", "the skip row to settle");
		assert.deepEqual(
			rows(home, "ops").map((row) => [row.source, row.text, row.deliver]),
			[["schedule", "[lịch: routine day bỏ qua: đã đủ 5 con]", 0]],
		);

		makeDue(home, "day");
		await until(() => nextAt(home, "day") > Date.now(), "the second refused time to pass");
		await pause(200);
		assert.equal(rows(home, "ops").length, 1);
		assert.equal(childCount(home), 5);
		assert.equal(wd.requests.filter(childRun).length, 0);
	} finally {
		await wd.stop();
	}
});

function lookHome(): string {
	const home = tempHome();
	withSpool(home, (spool) =>
		withSchedule(home, (schedule) => {
			schedule.seedLook(Date.now(), spool);
			schedule.seedTidy(Date.now(), spool);
			schedule.removeRoutine(TIDY_NAME);
		}),
	);
	makeDue(home, LOOK_NAME);
	return home;
}

test("a fresh home's seeded look that comes due starts one owner child with the look brief and inserts no owner row", async () => {
	const home = lookHome();
	const release = gate();
	const wd = await running(home, (request) => (childRun(request) ? held(request.signal, release.opened).then(() => "[im lặng]") : "không được gọi"));
	try {
		await until(() => withSpool(home, (spool) => spool.get("child-1-brief")?.status) === "running", "the look child to run its brief");
		const child = childOf(home, 1);
		assert.deepEqual([child?.parent, child?.routine, child?.status], ["owner", LOOK_NAME, "working"]);
		assert.equal(child?.brief.replace(/^\[lịch: routine look, hẹn [^\]]+\]\n/, ""), LOOK_NOTE);
		assert.notEqual(child?.brief, LOOK_NOTE);
		assert.equal(childCount(home), 1);
		assert.deepEqual(rows(home, "owner"), []);
	} finally {
		release.open();
		await wd.stop();
	}
});

test("a seeded look whose child answers [im lặng] leaves the owner conversation with no report row", async () => {
	const home = lookHome();
	const wd = await running(home, (request) => (childRun(request) ? "[im lặng]" : "không được gọi"));
	try {
		await until(() => childOf(home, 1)?.status === "done", "the quiet look child to finish");
		await pause(300);
		assert.equal(childOf(home, 1)?.routine, LOOK_NAME);
		assert.deepEqual(rows(home, "owner"), []);
		assert.equal(wd.requests.filter((request) => !childRun(request)).length, 0);
		assert.deepEqual(wd.telegram.texts(), []);
	} finally {
		await wd.stop();
	}
});
