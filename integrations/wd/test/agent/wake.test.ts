import { fauxAssistantMessage } from "@earendil-works/pi-ai/providers/faux";
import assert from "node:assert/strict";
import { test } from "node:test";
import { piSubmissions, tempHome, until, withSpool } from "../support.ts";
import {
	expectedKey,
	lastJson,
	REPORT_INSTRUCTION,
	runWd,
	spoolExists,
	startUnit,
	wakeArgv,
	wakeFrame,
} from "./wake.ts";

const SHORT_WAIT = { WD_AGENT_WAIT_SECS: "0.5" };

test("wd agent takes the exact wake argv with and without --deliver and --reply-to and prints status ok once the row is done", async () => {
	const home = tempHome();
	const unit = await startUnit(home, ["một", "hai", "ba", "bốn"]);
	const cases = [
		{ seq: 1, delivery: { deliver: false }, deliver: false, conversation: "ops" },
		{ seq: 2, delivery: { deliver: true }, deliver: true, conversation: "owner" },
		{ seq: 3, delivery: { deliver: true, replyTo: "777001" }, deliver: true, conversation: "owner" },
		{ seq: 4, delivery: { deliver: true, replyTo: "-100777" }, deliver: true, conversation: "owner" },
	];
	try {
		for (const item of cases) {
			const frame = wakeFrame("t-abc123", item.seq, `báo cáo ${item.seq}`, item.deliver ? REPORT_INSTRUCTION : undefined);
			const exit = await runWd(wakeArgv(frame, item.delivery), { WD_HOME: home });
			assert.equal(exit.code, 0, exit.stderr);
			assert.deepEqual(lastJson(exit.stdout), { status: "ok" });
			const row = withSpool(home, (spool) => spool.get(expectedKey(item.seq, frame)));
			assert.equal(row?.status, "done");
			assert.equal(row?.source, "wake");
			assert.equal(row?.text, frame);
			assert.equal(row?.deliver, item.deliver);
			assert.equal(row?.conversation, item.conversation);
		}
	} finally {
		await unit.stop();
	}
});

test("seq and corr come from the first waggledance tag even when the body carries #123 or a second tag", async () => {
	const home = tempHome();
	const frame = wakeFrame("t-abc123", 7, "đã sửa lỗi #123, xem thêm [waggledance#t-other #9]");
	const board = "Đây là danh sách các task đang mở: [waggledance#board #12] all — bảng việc: t-abc123 #4";
	for (const text of [frame, board]) {
		const exit = await runWd(wakeArgv(text, { deliver: false }), { WD_HOME: home, ...SHORT_WAIT });
		assert.notEqual(exit.code, 0);
	}
	const keys = withSpool(home, (spool) => spool.runnable().map((row) => row.key));
	assert.deepEqual(keys, [expectedKey(7, frame), expectedKey(12, board)]);
});

test("a frame with no seq-carrying waggledance tag exits non-zero with a JSON error and leaves the spool untouched", async () => {
	const fresh = tempHome();
	const tagless = ["tin nhắn #123 không có thẻ", "chỉ có corr: [waggledance#t-abc123] throwaway — kết quả: xong"];
	for (const text of tagless) {
		const exit = await runWd(wakeArgv(text, { deliver: true, replyTo: "42" }), { WD_HOME: fresh, ...SHORT_WAIT });
		assert.notEqual(exit.code, 0);
		assert.equal(lastJson(exit.stdout).status, "error");
		assert.match(String(lastJson(exit.stdout).error), /tag/);
	}
	assert.equal(spoolExists(fresh), false);

	const used = tempHome();
	withSpool(used, (spool) => spool.insert({ key: "tg-1", source: "telegram", text: "chào", deliver: true, conversation: "owner" }));
	const exit = await runWd(wakeArgv(tagless[0] as string, { deliver: false }), { WD_HOME: used, ...SHORT_WAIT });
	assert.notEqual(exit.code, 0);
	assert.deepEqual(
		withSpool(used, (spool) => spool.runnable().map((row) => [row.key, row.status, row.attempt])),
		[["tg-1", "pending", 1]],
	);
});

test("the same seq with two different frames gives two rows and two runs", async () => {
	const home = tempHome();
	const unit = await startUnit(home, ["lần một", "lần hai"]);
	const frames = [wakeFrame("t-abc123", 5, "báo cáo đầu"), wakeFrame("t-def456", 5, "báo cáo sau khi seq bị dùng lại")];
	try {
		for (const frame of frames) {
			const exit = await runWd(wakeArgv(frame, { deliver: false }), { WD_HOME: home });
			assert.equal(exit.code, 0, exit.stderr);
		}
		const rows = frames.map((frame) => withSpool(home, (spool) => spool.get(expectedKey(5, frame))));
		assert.deepEqual(
			rows.map((row) => [row?.status, row?.result]),
			[
				["done", "lần một"],
				["done", "lần hai"],
			],
		);
		assert.notEqual(rows[0]?.key, rows[1]?.key);
		assert.equal(unit.faux.state.callCount, 2);
	} finally {
		await unit.stop();
	}
});

test("a failed run makes wd agent exit non-zero, and the daemon's retry with the same frame runs attempt 2 and prints status ok", async () => {
	const home = tempHome();
	const frame = wakeFrame("t-abc123", 8, "leader đã xong");
	const key = expectedKey(8, frame);
	const unit = await startUnit(home, [
		() => {
			throw new Error("model provider is down");
		},
		fauxAssistantMessage("đã xử lý ở lần thử hai"),
	]);
	try {
		const first = await runWd(wakeArgv(frame, { deliver: false }), { WD_HOME: home });
		assert.notEqual(first.code, 0);
		assert.equal(lastJson(first.stdout).status, "error");
		assert.match(String(lastJson(first.stdout).error), /failed/);
		assert.deepEqual(
			withSpool(home, (spool) => [spool.get(key)?.status, spool.get(key)?.attempt]),
			["failed", 1],
		);

		const retry = await runWd(wakeArgv(frame, { deliver: false }), { WD_HOME: home });
		assert.equal(retry.code, 0, retry.stderr);
		assert.deepEqual(lastJson(retry.stdout), { status: "ok" });
		assert.deepEqual(
			withSpool(home, (spool) => [spool.get(key)?.status, spool.get(key)?.attempt, spool.get(key)?.result]),
			["done", 2, "đã xử lý ở lần thử hai"],
		);
	} finally {
		await unit.stop();
	}
	assert.deepEqual(
		(await piSubmissions(home)).map((submission) => submission.requestId),
		[`${key}#1`, `${key}#2`],
	);
});

test("a wait timeout exits non-zero, the row still runs once the unit starts, and the daemon's retry then prints ok without a second run", async () => {
	const home = tempHome();
	const frame = wakeFrame("t-abc123", 9, "báo cáo khi wd đang tắt");
	const key = expectedKey(9, frame);
	const timedOut = await runWd(wakeArgv(frame, { deliver: false }), { WD_HOME: home, ...SHORT_WAIT });
	assert.notEqual(timedOut.code, 0);
	assert.match(String(lastJson(timedOut.stdout).error), /did not end/);
	assert.equal(withSpool(home, (spool) => spool.get(key)?.status), "pending");

	const unit = await startUnit(home, ["chạy sau khi bật lại", "không được gọi"]);
	try {
		await until(() => withSpool(home, (spool) => spool.get(key)?.status) === "done", "the waiting row to run");
		const retry = await runWd(wakeArgv(frame, { deliver: false }), { WD_HOME: home });
		assert.equal(retry.code, 0, retry.stderr);
		assert.deepEqual(lastJson(retry.stdout), { status: "ok" });
		assert.equal(unit.faux.state.callCount, 1);
		assert.equal(withSpool(home, (spool) => spool.get(key)?.attempt), 1);
	} finally {
		await unit.stop();
	}
});

test("a silent wake row sends nothing to Telegram while a deliver wake row sends its answer", async () => {
	const home = tempHome();
	const unit = await startUnit(home, ["ghi chú im lặng", "Báo cáo cho anh"]);
	try {
		const silent = await runWd(wakeArgv(wakeFrame("t-abc123", 10, "việc của bảng"), { deliver: false }), { WD_HOME: home });
		assert.equal(silent.code, 0, silent.stderr);
		await new Promise((resolve) => setTimeout(resolve, 200));
		assert.deepEqual(unit.telegram.texts(), []);
		assert.ok(!unit.telegram.sent.some((entry) => entry.method === "sendChatAction"));

		const deliver = wakeFrame("t-def456", 11, "việc của anh", REPORT_INSTRUCTION);
		const loud = await runWd(wakeArgv(deliver, { deliver: true, replyTo: "42" }), { WD_HOME: home });
		assert.equal(loud.code, 0, loud.stderr);
		await until(() => unit.telegram.texts().length === 1, "the deliver row's answer");
		await new Promise((resolve) => setTimeout(resolve, 200));
		assert.deepEqual(unit.telegram.texts(), ["Báo cáo cho anh"]);
	} finally {
		await unit.stop();
	}
});

test("wd submit queues a row without waiting, and --wait prints the run's answer", async () => {
	const home = tempHome();
	const queued = await runWd(["submit", "--key", "board-7", "--source", "board"], { WD_HOME: home }, "bảng việc mới");
	assert.equal(queued.code, 0, queued.stderr);
	assert.deepEqual(lastJson(queued.stdout), { status: "queued" });
	const row = withSpool(home, (spool) => spool.get("board-7"));
	assert.deepEqual(
		[row?.status, row?.source, row?.text, row?.deliver, row?.conversation],
		["pending", "board", "bảng việc mới", false, "ops"],
	);

	const unit = await startUnit(home, ["đã ghi nhận bảng", "kết quả cho main"]);
	try {
		await until(() => withSpool(home, (spool) => spool.get("board-7")?.status) === "done", "the queued board row to run");
		const waited = await runWd(["submit", "--key", "main-1", "--source", "main", "--wait"], { WD_HOME: home }, "kiểm tra kho");
		assert.equal(waited.code, 0, waited.stderr);
		assert.equal(waited.stdout, "kết quả cho main\n");
		assert.equal(withSpool(home, (spool) => spool.get("main-1")?.conversation), "ops");
		assert.deepEqual(unit.telegram.texts(), []);
	} finally {
		await unit.stop();
	}
});
