import { fauxAssistantMessage } from "@earendil-works/pi-ai/providers/faux";
import assert from "node:assert/strict";
import { test } from "node:test";
import { startWd } from "../src/app.ts";
import {
	config,
	conversationUsage,
	fakeModel,
	fakeTelegram,
	lastUserText,
	message,
	OWNER,
	piSubmissions,
	tempHome,
	timing,
	until,
	withSpool,
} from "./support.ts";

test("updates from any chat but the owner's are ignored, submit nothing and still advance the offset", async () => {
	const home = tempHome();
	const telegram = await fakeTelegram([
		message(1, 99, "stranger"),
		message(2, -1001234, "group"),
		message(3, 420, "prefix of the owner id"),
		message(4, 4, "suffix"),
	]);
	const { models, faux } = fakeModel(["không được gọi"]);
	const wd = await startWd({ config: config(home, telegram.api), models, log: () => {}, fetch, timing });
	try {
		await until(() => telegram.polls.includes(5), "the offset to pass every stranger update");
		await new Promise((resolve) => setTimeout(resolve, 200));
		assert.equal(faux.state.callCount, 0);
		assert.deepEqual(telegram.texts(), []);
		assert.equal(withSpool(home, (spool) => spool.runnable().length), 0);
	} finally {
		await wd.stop();
		await telegram.close();
	}
	assert.deepEqual(await piSubmissions(home), []);
});

test("a 4000 character message is submitted whole, empty and sticker-only updates are skipped, and the offset passes them", async () => {
	const home = tempHome();
	const long = "y".repeat(3999) + "!";
	const telegram = await fakeTelegram([
		{ update_id: 10, message: { chat: { id: Number(OWNER) }, sticker: { file_id: "s" } } },
		message(11, OWNER, ""),
		{ update_id: 12 },
		message(13, OWNER, long),
		message(14, OWNER),
	]);
	const seen: string[] = [];
	const { models } = fakeModel([
		(context) => {
			seen.push(lastUserText(context));
			return fauxAssistantMessage("đã đọc");
		},
	]);
	const wd = await startWd({ config: config(home, telegram.api), models, log: () => {}, fetch, timing });
	try {
		await until(() => telegram.texts().length === 1, "the one reply");
		await until(() => telegram.polls.includes(15), "the offset to pass the trailing empty update");
		assert.deepEqual(seen, [long]);
		assert.deepEqual(
			withSpool(home, (spool) => ["tg-10", "tg-11", "tg-12", "tg-13", "tg-14"].map((key) => spool.get(key)?.text)),
			[undefined, undefined, undefined, long, undefined],
		);
	} finally {
		await wd.stop();
		await telegram.close();
	}
});

test("a 10000 character answer reaches the owner as three plain-text parts in order", async () => {
	const home = tempHome();
	const answer = "a".repeat(4096) + "b".repeat(4096) + "c".repeat(1808);
	const telegram = await fakeTelegram([message(1, OWNER, "viết dài")]);
	const { models } = fakeModel([answer]);
	const wd = await startWd({ config: config(home, telegram.api), models, log: () => {}, fetch, timing });
	try {
		await until(() => telegram.texts().length === 3, "three parts");
		await until(() => withSpool(home, (spool) => spool.get("tg-1")?.delivered) === 1, "delivery to finish");
		const sends = telegram.sent.filter((entry) => entry.method === "sendMessage");
		assert.deepEqual(
			sends.map((entry) => Object.keys(entry.body).sort()),
			[0, 1, 2].map(() => ["chat_id", "text"]),
		);
		assert.ok(sends.every((entry) => entry.body.chat_id === OWNER));
		assert.equal(telegram.texts().join(""), answer);
		assert.deepEqual(telegram.texts().map((text) => text[0]), ["a", "b", "c"]);
	} finally {
		await wd.stop();
		await telegram.close();
	}
});

test("two updates in one poll batch are submitted in update order and answered in that order", async () => {
	const home = tempHome();
	const telegram = await fakeTelegram([message(8, OWNER, "thứ nhất"), message(7, OWNER, "không theo id")].reverse());
	const seen: string[] = [];
	const answer = (context: Parameters<typeof lastUserText>[0]) => {
		const text = lastUserText(context);
		seen.push(text);
		return fauxAssistantMessage(`trả lời: ${text}`);
	};
	const { models } = fakeModel([answer, answer, answer]);
	const wd = await startWd({ config: config(home, telegram.api), models, log: () => {}, fetch, timing });
	try {
		await until(() => telegram.texts().length === 2, "two replies");
		const [first, second] = withSpool(home, (spool) => [spool.get("tg-7"), spool.get("tg-8")]);
		assert.ok(first && second && first.seq < second.seq);
		assert.equal(seen[0], "không theo id");
		assert.deepEqual(telegram.texts(), ["trả lời: không theo id", "trả lời: thứ nhất"]);
	} finally {
		await wd.stop();
		await telegram.close();
	}
	const submissions = await piSubmissions(home);
	assert.deepEqual(
		submissions.map((submission) => submission.requestId),
		["tg-7#1", "tg-8#1"],
	);
	assert.ok(Number(submissions[0]?.id) < Number(submissions[1]?.id));
});

test("50 updates queued during downtime give 50 submissions, none twice, and the offset ends at the last id plus one", async () => {
	const home = tempHome();
	const ids = Array.from({ length: 50 }, (_, index) => 1000 + index);
	const telegram = await fakeTelegram(
		ids.map((id) => message(id, OWNER, `việc ${id}`)),
		{ batch: 20 },
	);
	const answer = (context: Parameters<typeof lastUserText>[0]) => fauxAssistantMessage(`xong ${lastUserText(context)}`);
	const { models } = fakeModel(Array.from({ length: 60 }, () => answer));
	const wd = await startWd({ config: config(home, telegram.api), models, log: () => {}, fetch, timing });
	try {
		await until(
			() => withSpool(home, (spool) => ids.every((id) => spool.get(`tg-${id}`)?.delivered === 1)),
			"all 50 rows to be answered and delivered",
			60000,
		);
		await until(() => telegram.polls.includes(1050), "a poll at the final offset");
		assert.equal(withSpool(home, (spool) => spool.offset()), 1050);
		assert.ok(telegram.polls.every((offset) => offset === undefined || offset <= 1050));
	} finally {
		await wd.stop();
		await telegram.close();
	}
	const requests = (await piSubmissions(home)).map((submission) => submission.requestId);
	assert.equal(requests.length, 50);
	assert.equal(new Set(requests).size, 50);
	assert.deepEqual(requests, ids.map((id) => `tg-${id}#1`));
	assert.equal(new Set(telegram.texts()).size, telegram.texts().length);
});

test("a silent ops row sends nothing and its run records input tokens in the ops conversation", async () => {
	const home = tempHome();
	const telegram = await fakeTelegram([]);
	const { models } = fakeModel(["ghi chú nội bộ"]);
	const wd = await startWd({ config: config(home, telegram.api), models, log: () => {}, fetch, timing });
	let opsId = "";
	try {
		withSpool(home, (spool) =>
			spool.insert({
				key: "board-7",
				source: "board",
				text: "board: card 7 moved to review",
				deliver: false,
				conversation: "ops",
			}),
		);
		await until(() => withSpool(home, (spool) => spool.get("board-7")?.status) === "done", "the ops run");
		opsId = withSpool(home, (spool) => spool.meta("ops_conversation")) ?? "";
		await new Promise((resolve) => setTimeout(resolve, 200));
		assert.deepEqual(telegram.sent, []);
	} finally {
		await wd.stop();
		await telegram.close();
	}
	const [submission] = await piSubmissions(home);
	assert.equal(String(submission?.conversationId), opsId);
	const usage = await conversationUsage(home, Number(opsId));
	type Usage = { input: number; cacheRead: number; cacheWrite: number };
	const model = (usage as { models: Record<string, Usage> }).models["openai/gpt-6-astra"];
	assert.ok(model !== undefined, `ops usage has the model: ${JSON.stringify(usage)}`);
	assert.ok(model.input + model.cacheRead + model.cacheWrite > 0, `ops usage records input tokens: ${JSON.stringify(usage)}`);
});
