import assert from "node:assert/strict";
import { test } from "node:test";
import { startWd } from "../../src/app.ts";
import { BACK_LINE, noticeLine, readOutage, writeOutage } from "../../src/outage.ts";
import { collectLog, config, fakeModel, fakeTelegram, type FakeTelegram, message, OWNER, tempHome, timing, until, withSpool } from "../support.ts";
import { modelError, pause, RAW_FRAGMENTS, REFUSED } from "./support.ts";

const REFUSED_LINE = noticeLine({ cause: "refused_model", startedAt: 0, resumeAt: null, notified: false }, 0);

test("three refused-model runs send one owner line with no raw text, a restart sends nothing more, and the first good run sends one back line", async () => {
	const home = tempHome();
	const telegram = await fakeTelegram([message(1, OWNER, "một"), message(2, OWNER, "hai"), message(3, OWNER, "ba")]);
	const first = fakeModel([modelError(REFUSED), modelError(REFUSED), modelError(REFUSED)]);
	const { log, lines } = collectLog();
	try {
		await refusedThenBack(home, telegram, first, log, lines);
	} finally {
		await telegram.close();
	}
});

async function refusedThenBack(
	home: string,
	telegram: FakeTelegram,
	first: ReturnType<typeof fakeModel>,
	log: (line: string) => void,
	lines: string[],
) {
	let wd = await startWd({ config: config(home, telegram.api), models: first.models, log, fetch, timing });
	try {
		await until(
			() => withSpool(home, (spool) => ["tg-1", "tg-2", "tg-3"].every((key) => spool.get(key)?.status === "failed")),
			"three failed rows",
		);
		await until(() => withSpool(home, (spool) => readOutage(spool)?.notified === true), "the notice to be recorded");
		await pause(200);
	} finally {
		await wd.stop();
	}
	assert.equal(first.faux.state.callCount, 3);
	assert.deepEqual(telegram.texts(), [REFUSED_LINE]);
	withSpool(home, (spool) => {
		for (const key of ["tg-1", "tg-2", "tg-3"]) assert.equal(spool.get(key)?.result, "model_error");
	});
	assert.equal(lines.filter((line) => line.includes("outage opened")).length, 1);

	const second = fakeModel([modelError(REFUSED), "Đã ổn."]);
	wd = await startWd({ config: config(home, telegram.api), models: second.models, log, fetch, timing });
	try {
		await pause(300);
		assert.deepEqual(telegram.texts(), [REFUSED_LINE]);
		telegram.updates.push(message(4, OWNER, "bốn"));
		await until(() => withSpool(home, (spool) => spool.get("tg-4")?.status === "failed"), "the fourth row to fail");
		await pause(200);
		assert.deepEqual(telegram.texts(), [REFUSED_LINE]);
		telegram.updates.push(message(5, OWNER, "năm"));
		await until(() => telegram.texts().length === 3, "the back line and the answer");
		await pause(200);
	} finally {
		await wd.stop();
	}
	assert.deepEqual(telegram.texts(), [REFUSED_LINE, BACK_LINE, "Đã ổn."]);
	assert.equal(withSpool(home, (spool) => readOutage(spool)), undefined);
	for (const text of telegram.texts()) for (const raw of RAW_FRAGMENTS) assert.ok(!text.includes(raw), `${raw} reached Telegram`);
}

test("an outage opened but not yet announced is announced once on start, and not again after another restart", async () => {
	const home = tempHome();
	const outage = { cause: "provider_down" as const, startedAt: 1_700_000_000_000, resumeAt: null, notified: false };
	withSpool(home, (spool) => writeOutage(spool, outage));
	const telegram = await fakeTelegram([]);
	const { models } = fakeModel([]);
	try {
		let wd = await startWd({ config: config(home, telegram.api), models, log: () => {}, fetch, timing });
		try {
			await until(() => withSpool(home, (spool) => readOutage(spool)?.notified === true), "the notice to be recorded");
		} finally {
			await wd.stop();
		}
		wd = await startWd({ config: config(home, telegram.api), models, log: () => {}, fetch, timing });
		await pause(300);
		await wd.stop();
	} finally {
		await telegram.close();
	}
	assert.deepEqual(telegram.texts(), [noticeLine(outage, Date.now())]);
});
