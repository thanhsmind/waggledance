import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { test } from "node:test";
import { LOOK_NAME, Schedule } from "../../src/schedule.ts";
import { lastJson, runWd } from "../agent/wake.ts";
import { gate, held, type Request } from "../children/brain.ts";
import { tempHome, until, withSpool } from "../support.ts";
import { answerAfterTool, callTool, type ToolSeen } from "../tools/scratch.ts";
import { openScheduled } from "../schedule-surfaces/support.ts";
import { quietHome, running, withChildren, withSchedule } from "./support.ts";

async function wd(home: string, args: string[]) {
	const exit = await runWd(args, { WD_HOME: home });
	return { code: exit.code, stdout: exit.stdout, stderr: exit.stderr, json: () => lastJson(exit.stdout) };
}

const spoolBytes = (home: string) => createHash("sha256").update(readFileSync(join(home, "spool.db"))).digest("hex");

function seeded(home: string, briefs: string[]): void {
	withChildren(home, (children) => {
		for (const [index, brief] of briefs.entries()) assert.ok(children.startChild({ startKey: `seed-${index}`, parent: "owner", brief }, Date.now()).ok);
	});
}

test("wd children lists a child and wd children stop makes the running wd stop it, after which a second stop and an unknown id exit non-zero", async () => {
	const home = quietHome();
	seeded(home, ["đọc bảng"]);
	const release = gate();
	const live = await running(home, (request: Request) => held(request.signal, release.opened));
	try {
		await until(() => withSpool(home, (spool) => spool.get("child-1-brief")?.status) === "running", "the child to run its brief");
		const listed = await wd(home, ["children"]);
		assert.equal(listed.code, 0, listed.stdout + listed.stderr);
		const children = JSON.parse(listed.stdout) as Record<string, unknown>[];
		assert.deepEqual(
			children.map((child) => [child.id, child.parent, child.status, child.routine, child.ended, child.answer]),
			[[1, "owner", "working", null, null, null]],
		);
		assert.equal(children[0]?.brief, "đọc bảng");

		const stop = await wd(home, ["children", "stop", "1"]);
		assert.equal(stop.code, 0, stop.stdout + stop.stderr);
		assert.deepEqual(stop.json(), { id: 1, stop: "queued" });
		await until(() => withChildren(home, (store) => store.get(1)?.status) === "stopped", "the running wd to stop the child");
		await until(() => withSpool(home, (spool) => spool.get("child-1-brief")?.status) === "failed", "the brief row to end");
		assert.equal(withSpool(home, (spool) => spool.get("child-1-brief")?.result), "aborted");
		assert.deepEqual(live.telegram.texts(), []);

		const again = await wd(home, ["children", "stop", "1"]);
		assert.notEqual(again.code, 0);
		assert.match(again.stdout + again.stderr, /child 1 is stopped, not working/);
		const unknown = await wd(home, ["children", "stop", "9"]);
		assert.notEqual(unknown.code, 0);
		assert.match(unknown.stdout + unknown.stderr, /no child 9/);
	} finally {
		release.open();
		await live.stop();
	}
});

test("wd children, wd children stop on a working, done or unknown child never create pi.sqlite, and stop on a done child exits non-zero", async () => {
	const home = tempHome();
	seeded(home, ["một", "hai"]);
	withChildren(home, (children) => children.finish(2, "done", "xong rồi", Date.now()));
	const listed = await wd(home, ["children"]);
	assert.equal(listed.code, 0, listed.stdout + listed.stderr);
	assert.deepEqual(
		(JSON.parse(listed.stdout) as Record<string, unknown>[]).map((child) => [child.id, child.status, child.answer]),
		[[1, "working", null], [2, "done", "xong rồi"]],
	);
	const stop = await wd(home, ["children", "stop", "1"]);
	assert.deepEqual([stop.code, stop.json()], [0, { id: 1, stop: "queued" }]);
	const done = await wd(home, ["children", "stop", "2"]);
	assert.notEqual(done.code, 0);
	assert.match(done.stdout + done.stderr, /child 2 is done, not working/);
	const unknown = await wd(home, ["children", "stop", "7"]);
	assert.notEqual(unknown.code, 0);
	assert.deepEqual(
		withChildren(home, (children) => children.list().map((child) => [child.id, child.status, child.stopRequested])),
		[[1, "working", true], [2, "done", false]],
	);
	assert.ok(!existsSync(join(home, "pi.sqlite")));
});

test("wd status text and --json show the working children and pending stops and leave spool.db byte-identical", async () => {
	const home = tempHome();
	seeded(home, ["a", "b", "c"]);
	withChildren(home, (children) => {
		children.finish(3, "done", "x", Date.now());
		assert.ok(children.requestStop(2));
	});
	const before = spoolBytes(home);
	const text = await wd(home, ["status"]);
	const json = await wd(home, ["status", "--json"]);
	assert.equal(spoolBytes(home), before);
	assert.ok(!existsSync(join(home, "pi.sqlite")));
	assert.equal(text.code, 0, text.stdout + text.stderr);
	assert.match(text.stdout, /^children: 2 working, 1 stop pending$/m);
	assert.equal(json.code, 0, json.stdout + json.stderr);
	assert.deepEqual((JSON.parse(json.stdout) as { children: unknown }).children, { working: 2, stops: 1 });
});

test("wd status against a spool.db without a children table reports 0 working and creates no table", async () => {
	const home = tempHome();
	withSpool(home, () => {});
	const tables = () => {
		const db = new DatabaseSync(join(home, "spool.db"), { readOnly: true });
		try {
			return (db.prepare("SELECT name FROM sqlite_master WHERE type = 'table' AND name = 'children'").all() as unknown[]).length;
		} finally {
			db.close();
		}
	};
	assert.equal(tables(), 0);
	const text = await wd(home, ["status"]);
	const json = await wd(home, ["status", "--json"]);
	assert.equal(text.code, 0, text.stdout + text.stderr);
	assert.match(text.stdout, /^children: 0 working, 0 stops pending$/m);
	assert.deepEqual((JSON.parse(json.stdout) as { children: unknown }).children, { working: 0, stops: 0 });
	assert.equal(tables(), 0);
});

test("wd routine add --child sets the flag and lands in owner without --conversation, keeps ops when named, and routine list shows it", async () => {
	const home = tempHome();
	const owner = await wd(home, ["routine", "add", "soi", "--note", "xem runs", "--every", "1h", "--child"]);
	assert.equal(owner.code, 0, owner.stdout + owner.stderr);
	const routine = owner.json().routine as Record<string, unknown>;
	assert.deepEqual([routine.child, routine.conversation], [true, "owner"]);
	const ops = await wd(home, ["routine", "add", "dem", "--note", "đếm", "--every", "2h", "--child", "--conversation", "ops"]);
	assert.equal(ops.code, 0, ops.stdout + ops.stderr);
	const plain = await wd(home, ["routine", "add", "nhac", "--note", "nhắc", "--every", "1h"]);
	assert.equal(plain.code, 0, plain.stdout + plain.stderr);
	const listed = await wd(home, ["routine", "list"]);
	assert.deepEqual(
		(listed.json().routines as Record<string, unknown>[]).map((entry) => [entry.name, entry.child ?? false, entry.conversation]).sort(),
		[["dem", true, "ops"], ["nhac", false, "ops"], ["soi", true, "owner"]],
	);
	assert.deepEqual(
		withSchedule(home, (schedule) => schedule.listRoutines().map((entry) => [entry.name, entry.child]).sort()),
		[["dem", true], ["nhac", false], ["soi", true]],
	);
	assert.ok(!existsSync(join(home, "pi.sqlite")));
});

test("the seeded look has child false", () => {
	const home = tempHome();
	withSpool(home, (spool) => withSchedule(home, (schedule) => schedule.seedLook(Date.now(), spool)));
	const look = withSchedule(home, (schedule: Schedule) => schedule.listRoutines().find((routine) => routine.name === LOOK_NAME));
	assert.equal(look?.child, false);
});

test("routine_set with child true round-trips through routine_list", async () => {
	const seen: ToolSeen[] = [];
	const scheduled = await openScheduled(tempHome(), [
		callTool("routine_set", { name: "soi", note: "xem runs", every: "1h", child: true, conversation: "ops" }, "call-set"),
		answerAfterTool(seen),
		callTool("routine_list", {}, "call-list"),
		answerAfterTool(seen),
	]);
	try {
		await scheduled.ask("owner", "đặt routine", "surface#0");
		await scheduled.ask("owner", "liệt kê", "surface#1");
	} finally {
		await scheduled.close();
	}
	assert.deepEqual(seen.map((entry) => entry.isError), [false, false]);
	assert.equal((JSON.parse(seen[0]?.text ?? "") as Record<string, unknown>).child, true);
	const listed = JSON.parse(seen[1]?.text ?? "") as Record<string, unknown>[];
	assert.deepEqual(listed.map((entry) => [entry.name, entry.child, entry.conversation, entry.note]), [["soi", true, "ops", "xem runs"]]);
});
