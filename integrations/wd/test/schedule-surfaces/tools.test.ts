import assert from "node:assert/strict";
import { test } from "node:test";
import { localTime } from "../../src/outage.ts";
import type { Schedule } from "../../src/schedule.ts";
import type { Conversation } from "../../src/spool.ts";
import { tempHome } from "../support.ts";
import { answerAfterTool, callTool, PROJECT, type ToolSeen } from "../tools/scratch.ts";
import { openScheduled } from "./support.ts";

const HOUR = 3_600_000;

type Call = { readonly tool: string; readonly args: Record<string, unknown>; readonly id: string; readonly lane?: Conversation };

async function callTools<T>(calls: Call[], inspect: (schedule: Schedule) => T) {
	const seen: ToolSeen[] = [];
	const wd = await openScheduled(
		tempHome(),
		calls.flatMap((call) => [callTool(call.tool, call.args, call.id), answerAfterTool(seen)]),
	);
	try {
		for (const [index, call] of calls.entries()) await wd.ask(call.lane ?? "owner", `call ${call.tool}`, `surface#${index}`);
		assert.equal(seen.length, calls.length, "the model saw one result per call");
		return { seen, found: inspect(wd.schedule) };
	} finally {
		await wd.close();
	}
}

const json = (seen: ToolSeen | undefined) => {
	assert.ok(seen !== undefined);
	assert.equal(seen.isError, false, seen.text);
	return JSON.parse(seen.text) as Record<string, unknown>;
};

function tomorrowAtEight(): { text: string; at: number } {
	const day = new Date();
	day.setDate(day.getDate() + 1);
	const pad = (value: number) => String(value).padStart(2, "0");
	const text = `${day.getFullYear()}-${pad(day.getMonth() + 1)}-${pad(day.getDate())} 08:00`;
	return { text, at: new Date(day.getFullYear(), day.getMonth(), day.getDate(), 8, 0).getTime() };
}

test("wake_set with in stores a wake due that long from the call, and with at stores the local time given", async () => {
	const tomorrow = tomorrowAtEight();
	const before = Date.now();
	const { seen, found } = await callTools(
		[
			{ tool: "wake_set", args: { note: "xem build", in: "2h" }, id: "call-in" },
			{ tool: "wake_set", args: { note: "họp", at: tomorrow.text }, id: "call-at" },
		],
		(schedule) => schedule.listWakes(),
	);
	const after = Date.now();
	const [inWake, atWake] = [json(seen[0]), json(seen[1])];
	assert.ok((inWake.dueAt as number) >= before + 2 * HOUR && (inWake.dueAt as number) <= after + 2 * HOUR, `due ${inWake.dueAt}`);
	assert.equal(atWake.dueAt, tomorrow.at);
	assert.equal(atWake.due, localTime(tomorrow.at, after));
	assert.deepEqual(
		found.map((wake) => [wake.id, wake.dueAt, wake.note]).sort(),
		[
			[inWake.id, inWake.dueAt, "xem build"],
			[atWake.id, tomorrow.at, "họp"],
		].sort(),
	);
});

test("wake_set with both at and in, with neither, or with an at in the past is refused and stores nothing", async () => {
	const { seen, found } = await callTools(
		[
			{ tool: "wake_set", args: { note: "a", at: tomorrowAtEight().text, in: "1h" }, id: "call-both" },
			{ tool: "wake_set", args: { note: "b" }, id: "call-neither" },
			{ tool: "wake_set", args: { note: "c", at: "2020-01-01 08:00" }, id: "call-past" },
		],
		(schedule) => schedule.listWakes(),
	);
	assert.deepEqual(
		seen.map((result) => result.isError),
		[true, true, true],
	);
	assert.match(seen[0]?.text ?? "", /exactly one of at and in/);
	assert.match(seen[1]?.text ?? "", /exactly one of at and in/);
	assert.match(seen[2]?.text ?? "", /"2020-01-01 08:00" is not in the future/);
	assert.deepEqual(found, []);
});

test("a wake_set replayed with the same call id returns the first wake and adds nothing", async () => {
	const { seen, found } = await callTools(
		[
			{ tool: "wake_set", args: { note: "lần đầu", in: "1h" }, id: "call-replayed" },
			{ tool: "wake_set", args: { note: "lần hai", in: "3h" }, id: "call-replayed" },
		],
		(schedule) => schedule.listWakes(),
	);
	const [first, again] = [json(seen[0]), json(seen[1])];
	assert.deepEqual(again, first);
	assert.deepEqual(
		found.map((wake) => [wake.id, wake.note]),
		[[first.id, "lần đầu"]],
	);
});

test("wake_set without conversation stores the conversation it was called from, and for_owner marks it set by the owner", async () => {
	const { seen, found } = await callTools(
		[
			{ tool: "wake_set", args: { note: "từ owner", in: "1h", for_owner: true }, id: "call-owner", lane: "owner" },
			{ tool: "wake_set", args: { note: "từ ops", in: "2h" }, id: "call-ops", lane: "ops" },
		],
		(schedule) => schedule.listWakes(),
	);
	assert.deepEqual(
		seen.map((result) => [json(result).conversation, json(result).setBy]),
		[
			["owner", "owner"],
			["ops", "wd"],
		],
	);
	assert.deepEqual(
		found.map((wake) => [wake.note, wake.conversation, wake.setBy]),
		[
			["từ owner", "owner", "owner"],
			["từ ops", "ops", "wd"],
		],
	);
});

test("routine_set with a bad cron or a bad every returns a tool error naming the field and stores nothing", async () => {
	const { seen, found } = await callTools(
		[
			{ tool: "routine_set", args: { name: "sang", note: "n", cron: "61 8 * * *" }, id: "call-bad-cron" },
			{ tool: "routine_set", args: { name: "sang", note: "n", cron: "0 25 * * *" }, id: "call-bad-hour" },
			{ tool: "routine_set", args: { name: "sang", note: "n", every: "soon" }, id: "call-bad-every" },
		],
		(schedule) => schedule.listRoutines(),
	);
	assert.deepEqual(
		seen.map((result) => result.isError),
		[true, true, true],
	);
	assert.match(seen[0]?.text ?? "", /bad cron expression "61 8 \* \* \*": minute: 61 is out of range/);
	assert.match(seen[1]?.text ?? "", /hour: 25 is out of range/);
	assert.match(seen[2]?.text ?? "", /bad every "soon"/);
	assert.deepEqual(found, []);
});

test("routine_set on a taken name overwrites it and keeps one routine", async () => {
	const { seen, found } = await callTools(
		[
			{ tool: "routine_set", args: { name: "sang", note: "cũ", every: "1h" }, id: "call-first" },
			{ tool: "routine_set", args: { name: "sang", note: "mới", cron: "0 9 * * *", conversation: "ops" }, id: "call-second" },
		],
		(schedule) => schedule.listRoutines(),
	);
	assert.equal(json(seen[0]).everyMs, HOUR);
	assert.equal(json(seen[1]).cron, "0 9 * * *");
	assert.deepEqual(
		found.map((routine) => [routine.name, routine.note, routine.cron, routine.everyMs, routine.conversation]),
		[["sang", "mới", "0 9 * * *", null, "ops"]],
	);
});

test("wake_cancel and routine_remove remove their entry, and a missing one is a tool error", async () => {
	const { seen, found } = await callTools(
		[
			{ tool: "wake_set", args: { note: "huỷ tôi", in: "1h" }, id: "call-wake" },
			{ tool: "routine_set", args: { name: "bo", note: "xoá tôi", every: "1h" }, id: "call-routine" },
			{ tool: "wake_cancel", args: { id: 1 }, id: "call-cancel" },
			{ tool: "routine_remove", args: { name: "bo" }, id: "call-remove" },
			{ tool: "wake_cancel", args: { id: 99 }, id: "call-cancel-missing" },
			{ tool: "routine_remove", args: { name: "bo" }, id: "call-remove-missing" },
		],
		(schedule) => ({ wakes: schedule.listWakes(), cancelled: schedule.listWakes("cancelled"), routines: schedule.listRoutines() }),
	);
	assert.equal(json(seen[0]).id, 1);
	assert.deepEqual(json(seen[2]), { id: 1, cancelled: true });
	assert.deepEqual(json(seen[3]), { name: "bo", removed: true });
	assert.deepEqual(
		seen.slice(4).map((result) => result.isError),
		[true, true],
	);
	assert.deepEqual(found.wakes, []);
	assert.deepEqual(
		found.cancelled.map((wake) => wake.id),
		[1],
	);
	assert.deepEqual(found.routines, []);
});

test("a handoff while a schedule row runs carries origin telegram in the owner conversation and cron in ops", async () => {
	const wd = await openScheduled(tempHome(), [
		callTool("handoff", { project: PROJECT, task: "việc owner" }, "call-handoff-owner"),
		answerAfterTool([]),
		callTool("handoff", { project: PROJECT, task: "việc ops" }, "call-handoff-ops"),
		answerAfterTool([]),
		callTool("handoff", { project: PROJECT, task: "việc ops thường" }, "call-handoff-plain"),
		answerAfterTool([]),
	]);
	const runScheduled = async (conversation: Conversation, key: string, run: () => Promise<void>) => {
		wd.spool.insert({ key, source: "schedule", text: "[lịch]\nn", deliver: conversation === "owner", conversation });
		const row = wd.spool.get(key);
		assert.ok(row !== undefined);
		wd.spool.markRunning(row.seq, "1");
		await run();
		wd.spool.finish(row.seq, "done", "ok");
	};
	try {
		await runScheduled("owner", "wake-1", () => wd.ask("owner", "lịch owner", "origin#1"));
		await runScheduled("ops", "routine-r-1", () => wd.ask("ops", "lịch ops", "origin#2"));
		await wd.ask("ops", "không lịch", "origin#3");
	} finally {
		await wd.close();
	}
	assert.deepEqual(
		wd.mcp.map((call) => [call.tool, call.args.task, call.env.WAGGLEDANCE_ORIGIN]),
		[
			["waggledance_dispatch", "việc owner", "telegram"],
			["waggledance_dispatch", "việc ops", "cron"],
			["waggledance_dispatch", "việc ops thường", "session"],
		],
	);
});
