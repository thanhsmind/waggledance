import { fauxAssistantMessage } from "@earendil-works/pi-ai/providers/faux";
import assert from "node:assert/strict";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { test } from "node:test";
import { startWd } from "../../src/app.ts";
import { localTime } from "../../src/outage.ts";
import { LOOK_CRON, LOOK_NAME, Schedule, TIDY_CRON, TIDY_NAME, TIDY_NOTE } from "../../src/schedule.ts";
import { Spool } from "../../src/spool.ts";
import { pause, skewClock } from "../outage/support.ts";
import { config, fakeModel, fakeTelegram, lastUserText, tempHome, timing, until, withSpool } from "../support.ts";

const HOUR = 3_600_000;

type Row = { key: string; source: string; text: string; deliver: number; conversation: string; status: string; result: string | null; delivered: number };

function rows(home: string, prefix: string): Row[] {
	const db = new DatabaseSync(join(home, "spool.db"), { readOnly: true });
	try {
		return db.prepare("SELECT * FROM spool WHERE key LIKE ? ORDER BY seq").all(`${prefix}%`) as Row[];
	} finally {
		db.close();
	}
}

function withSchedule<T>(home: string, use: (schedule: Schedule) => T): T {
	const schedule = Schedule.open(join(home, "spool.db"));
	try {
		return use(schedule);
	} finally {
		schedule.close();
	}
}

function homeWithoutLook(): string {
	const home = tempHome();
	withSpool(home, (spool) => withSchedule(home, (schedule) => {
		schedule.seedLook(Date.now(), spool);
		schedule.seedTidy(Date.now(), spool);
		schedule.removeRoutine(LOOK_NAME);
		schedule.removeRoutine(TIDY_NAME);
	}));
	return home;
}

async function running(home: string, replies: Parameters<typeof fakeModel>[0]) {
	const telegram = await fakeTelegram([]);
	const { models, faux } = fakeModel(replies);
	const wd = await startWd({ config: config(home, telegram.api), models, log: () => {}, fetch, timing });
	return {
		telegram,
		faux,
		stop: async () => {
			await wd.stop();
			await telegram.close();
		},
	};
}

test("a due wake becomes one spool row keyed wake-<id> that runs in its conversation, its first line naming the local due time", async () => {
	const home = homeWithoutLook();
	const seen: string[] = [];
	const wd = await running(home, [
		(context) => {
			seen.push(lastUserText(context));
			return fauxAssistantMessage("đã ghi");
		},
	]);
	try {
		const dueAt = Date.now() + 300;
		const wake = withSchedule(home, (schedule) => schedule.addWake({ dueAt, note: "kiểm tra bản build", conversation: "ops", setBy: "cli" }));
		await until(() => rows(home, `wake-${wake.id}`)[0]?.status === "done", "the wake row to finish");
		const [row, ...extra] = rows(home, "wake-");
		assert.deepEqual(extra, []);
		assert.equal(row?.key, `wake-${wake.id}`);
		assert.equal(row?.source, "schedule");
		assert.equal(row?.conversation, "ops");
		assert.equal(row?.deliver, 0);
		assert.equal(row?.result, "đã ghi");
		const [first, note] = (row?.text ?? "").split("\n");
		assert.equal(first, `[lịch: wake ${wake.id}, hẹn ${localTime(dueAt, Date.now())}, đặt bởi cli]`);
		assert.equal(note, "kiểm tra bản build");
		assert.deepEqual(seen, [row?.text]);
		assert.deepEqual(withSchedule(home, (schedule) => schedule.listWakes("fired").map((fired) => fired.id)), [wake.id]);
	} finally {
		await wd.stop();
	}
	assert.deepEqual(wd.telegram.texts(), []);
});

test("a wake inserted before a crash, before markFired, fires once after reopening", async () => {
	const home = homeWithoutLook();
	const wake = withSchedule(home, (schedule) =>
		schedule.addWake({ dueAt: Date.now() - 1000, note: "một lần", conversation: "ops", setBy: "wd" }),
	);
	withSpool(home, (spool) =>
		spool.insert({ key: `wake-${wake.id}`, source: "schedule", text: "trước khi sập\nmột lần", deliver: false, conversation: "ops" }),
	);
	const wd = await running(home, ["xong", "không được gọi"]);
	try {
		await until(() => rows(home, `wake-${wake.id}`)[0]?.status === "done", "the row to finish");
		await until(() => withSchedule(home, (schedule) => schedule.listWakes().length === 0), "the wake to be marked fired");
		await pause(200);
		assert.equal(wd.faux.state.callCount, 1);
		const all = rows(home, "wake-");
		assert.equal(all.length, 1);
		assert.equal(all[0]?.text, "trước khi sập\nmột lần");
	} finally {
		await wd.stop();
	}
});

test("a routine due twice inserts two rows with distinct due keys", async () => {
	const home = homeWithoutLook();
	const created = Date.now();
	withSchedule(home, (schedule) => schedule.setRoutine({ name: "nhip", everyMs: HOUR, note: "đếm", conversation: "ops" }, created));
	const clock = skewClock();
	const wd = await running(home, ["một", "hai", "không được gọi"]);
	try {
		clock.advance(HOUR);
		await until(() => rows(home, "routine-nhip-")[0]?.status === "done", "the first routine row");
		clock.advance(HOUR);
		await until(() => rows(home, "routine-nhip-")[1]?.status === "done", "the second routine row");
		await pause(200);
		assert.deepEqual(
			rows(home, "routine-").map((row) => [row.key, row.result]),
			[
				[`routine-nhip-${created + HOUR}`, "một"],
				[`routine-nhip-${created + 2 * HOUR}`, "hai"],
			],
		);
		assert.equal(withSchedule(home, (schedule) => schedule.listRoutines()[0]?.nextAt), created + 3 * HOUR);
	} finally {
		clock.restore();
		await wd.stop();
	}
});

test("at start a past wake fires once and a routine time more than a minute ago is skipped to a future time", async () => {
	const home = homeWithoutLook();
	const created = Date.now() - 3 * HOUR;
	const wake = withSchedule(home, (schedule) => {
		schedule.setRoutine({ name: "nhip", everyMs: HOUR, note: "đếm", conversation: "ops" }, created);
		return schedule.addWake({ dueAt: Date.now() - 2 * HOUR, note: "lỡ hẹn", conversation: "ops", setBy: "wd" });
	});
	let wd = await running(home, ["đã làm", "không được gọi"]);
	try {
		await until(() => rows(home, `wake-${wake.id}`)[0]?.status === "done", "the missed wake to run");
		const routine = withSchedule(home, (schedule) => schedule.listRoutines()[0]);
		assert.equal(routine?.nextAt, created + 4 * HOUR);
		assert.ok((routine?.nextAt ?? 0) > Date.now());
		assert.equal(routine?.lastFiredAt, null);
		assert.deepEqual(rows(home, "routine-"), []);
	} finally {
		await wd.stop();
	}
	wd = await running(home, ["không được gọi"]);
	try {
		await pause(300);
		assert.equal(wd.faux.state.callCount, 0);
		assert.equal(rows(home, "wake-").length, 1);
	} finally {
		await wd.stop();
	}
});

test("while wd runs, a routine whose time is hours past inserts no row and moves its next time forward", async () => {
	const home = homeWithoutLook();
	const created = Date.now();
	withSchedule(home, (schedule) => schedule.setRoutine({ name: "nhip", everyMs: HOUR, note: "đếm", conversation: "ops" }, created));
	const clock = skewClock();
	const wd = await running(home, ["không được gọi"]);
	try {
		clock.advance(3 * HOUR);
		await until(() => withSchedule(home, (schedule) => schedule.listRoutines()[0]?.nextAt) === created + 4 * HOUR, "the skip");
		await pause(200);
		assert.deepEqual(rows(home, "routine-"), []);
		assert.equal(wd.faux.state.callCount, 0);
	} finally {
		clock.restore();
		await wd.stop();
	}
});

test("a routine due while its previous row is still running inserts no second row", async () => {
	const home = homeWithoutLook();
	const created = Date.now();
	withSchedule(home, (schedule) => schedule.setRoutine({ name: "nhip", everyMs: HOUR, note: "đếm", conversation: "ops" }, created));
	let release = false;
	const clock = skewClock();
	const wd = await running(home, [
		async () => {
			while (!release) await pause(20);
			return fauxAssistantMessage("chậm");
		},
		"không được gọi",
	]);
	try {
		clock.advance(HOUR);
		await until(() => rows(home, "routine-nhip-")[0]?.status === "running", "the first row to run");
		clock.advance(HOUR);
		await until(() => withSchedule(home, (schedule) => schedule.listRoutines()[0]?.nextAt) === created + 3 * HOUR, "the busy skip");
		assert.deepEqual(rows(home, "routine-").map((row) => row.key), [`routine-nhip-${created + HOUR}`]);
		release = true;
		await until(() => rows(home, "routine-nhip-")[0]?.status === "done", "the first row to finish");
		await pause(200);
		assert.equal(rows(home, "routine-").length, 1);
		assert.equal(wd.faux.state.callCount, 1);
	} finally {
		release = true;
		clock.restore();
		await wd.stop();
	}
});

test("look exists after the first start and is not added again after it is removed and wd restarts", async () => {
	const home = tempHome();
	let wd = await running(home, []);
	await wd.stop();
	const look = withSchedule(home, (schedule) => schedule.listRoutines().find((routine) => routine.name === LOOK_NAME));
	assert.equal(look?.cron, LOOK_CRON);
	assert.equal(look?.conversation, "owner");
	assert.ok((look?.nextAt ?? 0) > Date.now() - 60_000);
	assert.equal(withSchedule(home, (schedule) => schedule.removeRoutine(LOOK_NAME)), true);
	wd = await running(home, []);
	await wd.stop();
	assert.deepEqual(withSchedule(home, (schedule) => schedule.listRoutines().filter((routine) => routine.name === LOOK_NAME)), []);
});

test("memory-tidy exists after the first start in ops at 03:00 and is not added again after it is removed", async () => {
	const home = tempHome();
	let wd = await running(home, []);
	await wd.stop();
	const tidy = withSchedule(home, (schedule) => schedule.listRoutines().find((routine) => routine.name === TIDY_NAME));
	assert.equal(tidy?.cron, TIDY_CRON);
	assert.equal(tidy?.conversation, "ops");
	assert.equal(tidy?.note, TIDY_NOTE);
	assert.equal(new Date(tidy?.nextAt ?? 0).getHours(), 3);
	assert.equal(withSchedule(home, (schedule) => schedule.removeRoutine(TIDY_NAME)), true);
	wd = await running(home, []);
	await wd.stop();
	assert.deepEqual(withSchedule(home, (schedule) => schedule.listRoutines().filter((routine) => routine.name === TIDY_NAME)), []);
});

test("an owner schedule answer of [im lặng], spaced [im lặng] or nothing sends nothing, while a normal answer is sent", async () => {
	const home = homeWithoutLook();
	const answers: Record<string, string> = { "im-1": "[im lặng]", "im-2": "  [im lặng]\n", "im-3": "", "noi": "Anh cần duyệt PR #12." };
	const ids = withSchedule(home, (schedule) =>
		Object.keys(answers).map((note, index) =>
			schedule.addWake({ dueAt: Date.now() - 1000 + index, note, conversation: "owner", setBy: "wd" }).id,
		),
	);
	const reply = (context: Parameters<typeof lastUserText>[0]) => {
		const note = lastUserText(context).split("\n")[1] ?? "";
		return fauxAssistantMessage(answers[note] ?? "lạ");
	};
	const wd = await running(home, [reply, reply, reply, reply]);
	try {
		await until(() => ids.every((id) => rows(home, `wake-${id}`)[0]?.delivered === 1), "all four rows to be settled");
		await pause(300);
		assert.deepEqual(wd.telegram.texts(), ["Anh cần duyệt PR #12."]);
		assert.ok(!wd.telegram.sent.some((entry) => entry.method === "sendChatAction"));
		assert.deepEqual(
			rows(home, "wake-").map((row) => [row.deliver, row.status]),
			[
				[1, "done"],
				[1, "done"],
				[1, "done"],
				[1, "done"],
			],
		);
	} finally {
		await wd.stop();
	}
});
