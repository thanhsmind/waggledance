import assert from "node:assert/strict";
import { mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { startWd } from "../src/app.ts";
import { Spool } from "../src/spool.ts";
import { createServer } from "node:http";
import { API_KEY, collectLog, config, fakeModel, fakeTelegram, message, OWNER, TOKEN, timing, tempHome, until, withSpool } from "./support.ts";

test("an owner message gets the model's answer as a Telegram reply, and other chats are ignored", async () => {
	const home = mkdtempSync(join(tmpdir(), "wd-app-"));
	const telegram = await fakeTelegram([message(1, 99, "from a stranger"), message(2, OWNER, "chào wd"), message(3, OWNER)]);
	const { models, faux } = fakeModel(["Chào anh."]);
	const { log, lines } = collectLog();
	const wd = await startWd({ config: config(home, telegram.api), models, log, fetch, timing });
	try {
		await until(() => telegram.texts().length === 1, "the reply");
		assert.deepEqual(telegram.texts(), ["Chào anh."]);
		assert.equal(telegram.sent.find((entry) => entry.method === "sendMessage")?.body.chat_id, OWNER);
		assert.equal(faux.state.callCount, 1);
		await until(() => Math.max(...telegram.polls.map((offset) => offset ?? 0)) === 4, "offset to pass the empty update");
	} finally {
		await wd.stop();
		await telegram.close();
	}
	assert.ok(lines.every((line) => !line.includes(TOKEN) && !line.includes("sk-secret-2")));
});

test("a spool row with deliver off runs the model and sends nothing", async () => {
	const home = mkdtempSync(join(tmpdir(), "wd-app-"));
	const telegram = await fakeTelegram([]);
	const { models, faux } = fakeModel(["ghi chú nội bộ"]);
	const wd = await startWd({ config: config(home, telegram.api), models, log: () => {}, fetch, timing });
	const writer = Spool.open(join(home, "spool.db"));
	try {
		writer.insert({ key: "board-1", source: "board", text: "board update", deliver: false, conversation: "ops" });
		await until(() => writer.get("board-1")?.status === "done", "the ops row to finish");
		assert.equal(writer.get("board-1")?.result, "ghi chú nội bộ");
		assert.equal(faux.state.callCount, 1);
		await new Promise((resolve) => setTimeout(resolve, 200));
		assert.deepEqual(telegram.texts(), []);
		assert.ok(!telegram.sent.some((entry) => entry.method === "sendChatAction"));
	} finally {
		writer.close();
		await wd.stop();
		await telegram.close();
	}
});

test("a 10000 character answer is sent as three parts and recorded in the outbox", async () => {
	const home = mkdtempSync(join(tmpdir(), "wd-app-"));
	const telegram = await fakeTelegram([message(1, OWNER, "viết dài")]);
	const { models } = fakeModel(["x".repeat(10000)]);
	const wd = await startWd({ config: config(home, telegram.api), models, log: () => {}, fetch, timing });
	try {
		await until(() => telegram.texts().length === 3, "three parts");
		assert.deepEqual(telegram.texts().map((text) => text.length), [4096, 4096, 1808]);
		const reader = Spool.open(join(home, "spool.db"));
		const submissionId = reader.get("tg-1")?.submissionId;
		assert.ok(submissionId);
		await until(() => reader.undelivered().length === 0, "delivery to finish");
		for (const index of [0, 1, 2]) assert.equal(reader.hasPart(submissionId, index), true);
		reader.close();
	} finally {
		await wd.stop();
		await telegram.close();
	}
});

test("an update replayed after a restart is submitted to the model once", async () => {
	const home = mkdtempSync(join(tmpdir(), "wd-app-"));
	const telegram = await fakeTelegram([message(5, OWNER, "một lần thôi")]);
	const first = fakeModel(["đã nhận"]);
	let wd = await startWd({ config: config(home, telegram.api), models: first.models, log: () => {}, fetch, timing });
	await until(() => telegram.texts().length === 1, "the first reply");
	await wd.stop();
	const crashed = Spool.open(join(home, "spool.db"));
	crashed.setMeta("telegram_offset", "5");
	crashed.close();
	const second = fakeModel(["không được gọi"]);
	wd = await startWd({ config: config(home, telegram.api), models: second.models, log: () => {}, fetch, timing });
	try {
		await until(() => telegram.polls.filter((offset) => offset === 5).length >= 1, "the replayed poll");
		await new Promise((resolve) => setTimeout(resolve, 300));
		assert.equal(first.faux.state.callCount, 1);
		assert.equal(second.faux.state.callCount, 0);
		assert.deepEqual(telegram.texts(), ["đã nhận"]);
	} finally {
		await wd.stop();
		await telegram.close();
	}
});

test("a second wd process on the same home is refused", async () => {
	const home = mkdtempSync(join(tmpdir(), "wd-app-"));
	const telegram = await fakeTelegram([]);
	const { models } = fakeModel([]);
	const wd = await startWd({ config: config(home, telegram.api), models, log: () => {}, fetch, timing });
	try {
		await assert.rejects(
			startWd({ config: config(home, telegram.api), models, log: () => {}, fetch, timing }),
			/another wd process/,
		);
	} finally {
		await wd.stop();
		await telegram.close();
	}
});

test("a send that fails five times is marked dead with one log line and not retried again", async () => {
	const home = mkdtempSync(join(tmpdir(), "wd-app-"));
	const telegram = await fakeTelegram([message(1, OWNER, "gửi hỏng")]);
	const { models } = fakeModel(["câu trả lời"]);
	const { log, lines } = collectLog();
	let attempts = 0;
	const flaky: typeof fetch = async (input, init) => {
		if (String(input).endsWith("/sendMessage")) {
			attempts += 1;
			return new Response(JSON.stringify({ ok: false, description: "Too Many Requests" }), { status: 429 });
		}
		return fetch(input, init);
	};
	const wd = await startWd({ config: config(home, telegram.api), models, log, fetch: flaky, timing });
	try {
		const reader = Spool.open(join(home, "spool.db"));
		await until(() => reader.get("tg-1")?.delivered === 2, "the row to be marked dead");
		reader.close();
		assert.equal(attempts, 5);
		assert.equal(lines.filter((line) => line.includes("outbox dead")).length, 1);
		assert.deepEqual(telegram.texts(), []);
	} finally {
		await wd.stop();
		await telegram.close();
	}
});

async function lateBoard(failures: number) {
	const bodies: Record<string, unknown>[] = [];
	const server = createServer(async (request, response) => {
		let body = "";
		for await (const chunk of request) body += chunk;
		bodies.push(JSON.parse(body) as Record<string, unknown>);
		const fail = bodies.length <= failures;
		response.writeHead(fail ? 500 : 200, { "content-type": "application/json" });
		response.end(JSON.stringify(fail ? { error: "board down" } : { ok: true }));
	});
	await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
	const address = server.address() as { port: number };
	return { bodies, url: `http://127.0.0.1:${address.port}`, close: () => new Promise<void>((resolve) => server.close(() => resolve())) };
}

const LATE_TEXT = "Anh Thành nhắn trong trang Chat của board, về task WD-7:\nNO_ASK\nlàm xong chưa";
const BOARD_TOKEN = "board-secret-late-1";

test("an abandoned board row posts its answer to the board chat once, and a restart does not post again", async () => {
	const home = tempHome();
	const telegram = await fakeTelegram([]);
	const board = await lateBoard(2);
	const { models } = fakeModel(["Xong rồi.", "không được gọi"]);
	const { log, lines } = collectLog([TOKEN, API_KEY, OWNER, BOARD_TOKEN]);
	const withBoard = { ...config(home, telegram.api), board: { url: board.url, token: BOARD_TOKEN, tokenFile: "/nonexistent" } };
	const writer = Spool.open(join(home, "spool.db"));
	writer.insert({ key: "msg-1", source: "board", text: LATE_TEXT, deliver: false, conversation: "ops" });
	assert.equal(writer.abandon("msg-1"), true);
	writer.insert({ key: "msg-2", source: "board", text: LATE_TEXT, deliver: false, conversation: "ops" });
	writer.close();
	const wd = await startWd({ config: withBoard, models, log, fetch, timing });
	try {
		await until(() => board.bodies.length === 3, "two failures and one post");
		assert.deepEqual(board.bodies[2], { text: "Xong rồi.", task: "WD-7", request_id: "late-msg-1" });
		await until(() => withSpool(home, (spool) => spool.get("msg-2")?.status) === "done", "the in-time row to finish");
	} finally {
		await wd.stop();
	}
	assert.equal(board.bodies.length, 3);
	assert.ok(lines.some((line) => line.includes("late board answer failed")));
	assert.ok(lines.every((line) => !line.includes(BOARD_TOKEN)));
	const again = await startWd({ config: withBoard, models, log, fetch, timing });
	await new Promise((resolve) => setTimeout(resolve, 300));
	await again.stop();
	await board.close();
	await telegram.close();
	assert.equal(board.bodies.length, 3);
});
