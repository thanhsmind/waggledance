import assert from "node:assert/strict";
import { test } from "node:test";
import { startWd } from "../../src/app.ts";
import { BACK_LINE, localTime, noticeLine, readOutage, writeOutage } from "../../src/outage.ts";
import { lastJson, runWd, wakeArgv, wakeFrame, expectedKey } from "../agent/wake.ts";
import { config, fakeModel, fakeTelegram, message, OWNER, tempHome, timing, until, withSpool } from "../support.ts";
import { modelError, pause, RAW_FRAGMENTS, skewClock, USAGE_LIMIT } from "./support.ts";

const MINUTE = 60_000;

test("a usage-limit failure holds the row and a row that arrives mid-hold, starts no run before the resume time, and runs each once after it", async () => {
	const clock = skewClock();
	const home = tempHome();
	const telegram = await fakeTelegram([message(1, OWNER, "chào wd")]);
	const { models, faux } = fakeModel([modelError(USAGE_LIMIT), "Chào anh.", "ghi chú"]);
	const wd = await startWd({ config: config(home, telegram.api), models, log: () => {}, fetch, timing });
	try {
		await until(() => withSpool(home, (spool) => readOutage(spool)?.notified === true), "the notice to be recorded");
		const failedAt = Date.now();
		const outage = withSpool(home, (spool) => readOutage(spool));
		assert.equal(outage?.cause, "usage_limit");
		assert.ok(outage?.resumeAt !== null && outage !== undefined);
		assert.ok(Math.abs((outage.resumeAt as number) - (failedAt + 42 * MINUTE)) < 5_000);
		assert.deepEqual(telegram.texts(), [noticeLine(outage, failedAt)]);
		assert.ok((telegram.texts()[0] as string).includes(localTime(outage.resumeAt as number, failedAt)));
		withSpool(home, (spool) => {
			const row = spool.get("tg-1");
			assert.equal(row?.status, "pending");
			assert.equal(row?.attempt, 2);
			spool.insert({ key: "board-1", source: "board", text: "bảng việc", deliver: false, conversation: "ops" });
		});
		clock.advance(41 * MINUTE);
		await pause(300);
		assert.equal(faux.state.callCount, 1);
		assert.deepEqual(
			withSpool(home, (spool) => [spool.get("tg-1")?.status, spool.get("board-1")?.status]),
			["pending", "pending"],
		);
		clock.advance(2 * MINUTE);
		await until(
			() => withSpool(home, (spool) => spool.get("tg-1")?.status === "done" && spool.get("board-1")?.status === "done"),
			"both held rows to run",
		);
		await until(() => telegram.texts().length === 3, "the back line and the answer");
		await pause(300);
		assert.equal(faux.state.callCount, 3);
		assert.deepEqual(telegram.texts().slice(1), [BACK_LINE, "Chào anh."]);
		assert.equal(withSpool(home, (spool) => readOutage(spool)), undefined);
		for (const text of telegram.texts()) for (const raw of RAW_FRAGMENTS) assert.ok(!text.includes(raw), `${raw} reached Telegram`);
	} finally {
		await wd.stop();
		await telegram.close();
		clock.restore();
	}
});

test("during a hold wd agent prints status ok without waiting and wd submit --wait exits non-zero naming the resume time", async () => {
	const home = tempHome();
	const resumeAt = Date.now() + 42 * MINUTE;
	withSpool(home, (spool) => writeOutage(spool, { cause: "usage_limit", startedAt: Date.now(), resumeAt, notified: true, closed: false }));
	const env = { WD_HOME: home, WD_AGENT_WAIT_SECS: "20" };

	const frame = wakeFrame("t-hold01", 3, "báo cáo trong lúc giữ");
	const started = Date.now();
	const agent = await runWd(wakeArgv(frame, { deliver: false }), env);
	assert.equal(agent.code, 0, agent.stderr);
	assert.deepEqual(lastJson(agent.stdout), { status: "ok" });

	const submit = await runWd(["submit", "--key", "main-9", "--source", "main", "--wait"], env, "kiểm tra kho");
	assert.ok(Date.now() - started < 10_000, "neither command waited for a run");
	assert.notEqual(submit.code, 0);
	const error = String(lastJson(submit.stdout).error);
	assert.ok(error.includes(localTime(resumeAt, Date.now())), error);
	assert.match(error, /main-9 stays queued/);

	assert.deepEqual(
		withSpool(home, (spool) => spool.runnable().map((row) => [row.key, row.status])),
		[[expectedKey(3, frame), "pending"], ["main-9", "pending"]],
	);
});
