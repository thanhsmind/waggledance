import { createModels } from "@earendil-works/pi-ai/models";
import { fauxAssistantMessage, fauxProvider } from "@earendil-works/pi-ai/providers/faux";
import assert from "node:assert/strict";
import { mkdtempSync } from "node:fs";
import { createServer, type Server } from "node:http";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { startWd } from "../src/app.ts";
import type { Config } from "../src/config.ts";
import { createLogger } from "../src/log.ts";
import { Spool } from "../src/spool.ts";

const TOKEN = "tok-secret-1";
const OWNER = "42";

type Sent = { method: string; body: Record<string, unknown> };

async function fakeTelegram(updates: { update_id: number; message?: object }[]) {
	const sent: Sent[] = [];
	const polls: (number | undefined)[] = [];
	const server: Server = createServer((req, res) => {
		const chunks: Buffer[] = [];
		req.on("data", (chunk) => chunks.push(chunk));
		req.on("end", () => {
			const method = req.url?.split("/").pop() ?? "";
			const body = JSON.parse(Buffer.concat(chunks).toString() || "{}") as Record<string, unknown>;
			res.setHeader("content-type", "application/json");
			if (!req.url?.includes(`/bot${TOKEN}/`)) {
				res.statusCode = 404;
				res.end(JSON.stringify({ ok: false, description: "bad token" }));
				return;
			}
			if (method === "getUpdates") {
				const offset = body.offset as number | undefined;
				polls.push(offset);
				const fresh = updates.filter((update) => offset === undefined || update.update_id >= offset);
				if (fresh.length > 0) return void res.end(JSON.stringify({ ok: true, result: fresh }));
				setTimeout(() => res.end(JSON.stringify({ ok: true, result: [] })), 30);
				return;
			}
			sent.push({ method, body });
			res.end(JSON.stringify({ ok: true, result: true }));
		});
	});
	await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
	const address = server.address();
	assert.ok(address !== null && typeof address === "object");
	return {
		api: `http://127.0.0.1:${address.port}`,
		sent,
		polls,
		texts: () => sent.filter((entry) => entry.method === "sendMessage").map((entry) => entry.body.text as string),
		close: () => new Promise<void>((resolve) => server.close(() => resolve())),
	};
}

function fakeModel(replies: string[]) {
	const faux = fauxProvider({ provider: "openai", models: [{ id: "gpt-6-astra" }] });
	faux.setResponses(replies.map((reply) => fauxAssistantMessage(reply)));
	const models = createModels();
	models.setProvider(faux.provider);
	return { models, faux };
}

function config(home: string, api: string): Config {
	return {
		telegramToken: TOKEN,
		ownerChatId: OWNER,
		openaiApiKey: "sk-secret-2",
		home,
		model: "openai/gpt-6-astra",
		telegramApi: api,
	};
}

const timing = { drainMs: 20, pollSeconds: 0, retryDelayMs: 10, typingMs: 1000 };

async function until(check: () => boolean, what: string, ms = 8000) {
	const deadline = Date.now() + ms;
	while (!check()) {
		if (Date.now() > deadline) assert.fail(`timed out waiting for ${what}`);
		await new Promise((resolve) => setTimeout(resolve, 20));
	}
}

const message = (id: number, chat: number | string, text?: string) => ({
	update_id: id,
	message: { chat: { id: Number(chat) }, ...(text === undefined ? {} : { text }) },
});

function collectLog() {
	const lines: string[] = [];
	return { lines, log: createLogger([TOKEN, "sk-secret-2", OWNER], (line) => lines.push(line)) };
}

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
