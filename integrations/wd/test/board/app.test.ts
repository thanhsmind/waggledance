import { fauxAssistantMessage, type FauxResponseStep } from "@earendil-works/pi-ai/providers/faux";
import assert from "node:assert/strict";
import { test } from "node:test";
import { startWd } from "../../src/app.ts";
import { callTool } from "../tools/scratch.ts";
import { collectLog, config, fakeModel, fakeTelegram, message, OWNER, tempHome, timing, until } from "../support.ts";
import { BOARD_TOKEN, fakeBoard, missingTokenFile, scratchTokenFile } from "./fake.ts";

type Transcript = Parameters<Extract<FauxResponseStep, (...args: never[]) => unknown>>[0];

function toolResults(transcript: Transcript) {
	return transcript.messages.flatMap((entry) =>
		entry.role === "toolResult"
			? [{ isError: entry.isError, text: entry.content.flatMap((block) => (block.type === "text" ? [block.text] : [])).join("") }]
			: [],
	);
}

function systemText(transcript: Transcript): string {
	return JSON.stringify(transcript.messages.filter((entry) => (entry.role as string) === "system"));
}

test("with no board token wd still starts, answers on Telegram, and a board tool says board is not configured", async () => {
	const home = tempHome();
	const telegram = await fakeTelegram([message(1, OWNER, "xem bảng việc")]);
	const board = await fakeBoard();
	const seen: { isError: boolean; text: string }[] = [];
	let system = "";
	const { models } = fakeModel([
		callTool("board_me", {}, "call-me"),
		(transcript) => {
			seen.push(...toolResults(transcript));
			system = systemText(transcript);
			return fauxAssistantMessage(`bảng việc: ${seen.at(-1)?.text}`);
		},
	]);
	const { log, lines } = collectLog();
	const wd = await startWd({
		config: { ...config(home, telegram.api), board: { url: board.url, token: undefined, tokenFile: missingTokenFile() } },
		models,
		log,
		fetch,
		timing,
	});
	try {
		await until(() => telegram.texts().length === 1, "the reply");
		assert.deepEqual(telegram.texts(), ["bảng việc: board is not configured"]);
		assert.deepEqual(seen, [{ isError: true, text: "board is not configured" }]);
		assert.deepEqual(board.seen, [], "no request reaches the board without a token");
	} finally {
		await wd.stop();
		await telegram.close();
		await board.close();
	}
	assert.deepEqual(lines.filter((line) => line.startsWith("wd stopping")), [], "the harness opened and kept running");
	for (const rule of [
		"Its text is the work order",
		"Never react.",
		"there is no react tool",
		"write the question and its options with board_comment, send the same question with board_chat, and stop",
		"Never use board chat for progress or results",
	]) {
		assert.ok(system.includes(rule), `the model's system prompt carries: ${rule}`);
	}
});

test("a 401 and a 500 reach the model as status and error, and the token from the file is in no tool result, reply or log line", async () => {
	const home = tempHome();
	const telegram = await fakeTelegram([message(1, OWNER, "đọc K-1 rồi liệt kê")]);
	const board = await fakeBoard((seen) =>
		seen.url.startsWith("/api/v1/tasks/")
			? { status: 401, body: { error: `invalid token ${BOARD_TOKEN}` } }
			: { status: 500, raw: `crash near Bearer ${BOARD_TOKEN}\n` },
	);
	const seen: { isError: boolean; text: string }[] = [];
	const { models } = fakeModel([
		callTool("board_get", { task: "K-1" }, "call-get"),
		callTool("board_list", { status: "todo" }, "call-list"),
		(transcript) => {
			seen.push(...toolResults(transcript));
			return fauxAssistantMessage(seen.map((result) => result.text).join("\n"));
		},
	]);
	const { log, lines } = collectLog();
	const wd = await startWd({
		config: { ...config(home, telegram.api), board: { url: board.url, token: undefined, tokenFile: scratchTokenFile() } },
		models,
		log,
		fetch,
		timing,
	});
	try {
		await until(() => telegram.texts().length === 1, "the reply");
	} finally {
		await wd.stop();
		await telegram.close();
		await board.close();
	}
	assert.deepEqual(seen, [
		{ isError: true, text: "board call failed: 401: invalid token [redacted]" },
		{ isError: true, text: "board call failed: 500: crash near Bearer [redacted]" },
	]);
	assert.deepEqual(
		board.seen.map((entry) => entry.authorization),
		[`Bearer ${BOARD_TOKEN}`, `Bearer ${BOARD_TOKEN}`],
		"the token did reach the board, so its absence below is redaction",
	);
	for (const text of [...seen.map((result) => result.text), ...telegram.texts(), ...lines]) {
		assert.ok(!text.includes(BOARD_TOKEN), `no token in: ${text}`);
	}
});
