import assert from "node:assert/strict";
import { mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { createBoard } from "../../src/board.ts";
import { loadConfig } from "../../src/config.ts";
import { boardRequestId, createBoardTools } from "../../src/tools/board.ts";
import { BOARD_TOKEN, boardOn, type FakeBoard, fakeBoard, scratchTokenFile } from "./fake.ts";

type ToolResult = { output: { type: string; text: string }[]; isError: boolean };

function toolsOn(board: FakeBoard, tokenFile = scratchTokenFile()) {
	const tools = createBoardTools(boardOn(board.url, tokenFile));
	return async (name: string, args: Record<string, unknown>, callId = `call-${name}`): Promise<ToolResult> => {
		const tool = tools.find((entry) => entry.name === name);
		assert.ok(tool !== undefined, `${name} exists`);
		return (await tool.execute(args as never, { callId } as never)) as ToolResult;
	};
}

const body = (seen: { body: string }) => (seen.body === "" ? undefined : (JSON.parse(seen.body) as Record<string, unknown>));

test("every board tool route sends bearer auth from the token file and json to /api/v1", async () => {
	const board = await fakeBoard(() => ({ status: 200, body: { ok: true } }));
	try {
		const run = toolsOn(board);
		const calls: [string, Record<string, unknown>, string, string, Record<string, unknown> | undefined][] = [
			["board_me", {}, "GET", "/api/v1/me", undefined],
			["board_standard", {}, "GET", "/api/v1/standard", undefined],
			["board_inbox", { since: "2026-12-01T00:00:00Z", for: "all" }, "GET", "/api/v1/inbox?since=2026-12-01T00%3A00%3A00Z&for=all", undefined],
			["board_list", { project: "p", status: "todo,progress", limit: 5 }, "GET", "/api/v1/tasks?project=p&status=todo%2Cprogress&limit=5", undefined],
			["board_get", { task: "K-1" }, "GET", "/api/v1/tasks/K-1", undefined],
			["board_update", { task: "K-1", status: "progress", blocked_by: ["K-2"] }, "PATCH", "/api/v1/tasks/K-1", { status: "progress", blocked_by: ["K-2"] }],
			["board_comment", { task: "K-1", text: "bằng chứng" }, "POST", "/api/v1/tasks/K-1/comments", { text: "bằng chứng", request_id: boardRequestId("call-board_comment") }],
			["board_subtasks", { task: "K-1", titles: ["[SUB-01] a"] }, "POST", "/api/v1/tasks/K-1/subtasks", { titles: ["[SUB-01] a"] }],
			["board_subtasks", { task: "K-1", subtask: "S 1", done: true }, "PATCH", "/api/v1/tasks/K-1/subtasks/S%201", { done: true }],
			["board_finish", { task: "K-1", evidence: "docs/x.md", status: "review" }, "POST", "/api/v1/tasks/K-1/finish", { evidence: "docs/x.md", status: "review", request_id: boardRequestId("call-board_finish") }],
			["board_create", { project: "p", title: "t", time: "09:00" }, "POST", "/api/v1/tasks", { project: "p", title: "t", time: "09:00", request_id: boardRequestId("call-board_create") }],
			["board_chat", { text: "chọn A hay B?", task: "K-1" }, "POST", "/api/v1/chat", { text: "chọn A hay B?", task: "K-1", request_id: boardRequestId("call-board_chat") }],
		];
		for (const [name, args] of calls) {
			const result = await run(name, args);
			assert.equal(result.isError, false, `${name}: ${result.output[0]?.text}`);
			assert.equal(result.output[0]?.text, '{"ok":true}');
		}
		assert.equal(board.seen.length, calls.length);
		for (const [index, [name, , method, url, payload]] of calls.entries()) {
			const seen = board.seen[index];
			assert.ok(seen !== undefined);
			assert.equal(seen.method, method, name);
			assert.equal(seen.url, url, name);
			assert.equal(seen.authorization, `Bearer ${BOARD_TOKEN}`, name);
			assert.equal(seen.contentType, "application/json", name);
			assert.deepEqual(body(seen), payload, name);
		}
		const toolNames = new Set(createBoardTools(async () => ({})).map((tool) => tool.name));
		assert.deepEqual(new Set(calls.map(([name]) => name)), toolNames, "the table covers every board tool");
	} finally {
		await board.close();
	}
});

test("TASKBOARD_TOKEN from the environment reaches the wire ahead of a token file that also exists", async () => {
	const board = await fakeBoard();
	try {
		const dir = mkdtempSync(join(tmpdir(), "wd-board-env-"));
		const envFile = join(dir, "wd.env");
		writeFileSync(envFile, ["WD_TELEGRAM_TOKEN=t", "WD_OWNER_CHAT_ID=42", "OPENAI_API_KEY=k", `TASKBOARD_URL=${board.url}`].join("\n"));
		const fileToken = scratchTokenFile("token-from-file\n");
		const fromEnv = loadConfig({ WD_ENV_FILE: envFile, TASKBOARD_TOKEN: "token-from-env", TASKBOARD_TOKEN_FILE: fileToken }, { repoRoot: undefined });
		const withoutEnv = loadConfig({ WD_ENV_FILE: envFile, TASKBOARD_TOKEN_FILE: fileToken }, { repoRoot: undefined });
		assert.ok(fromEnv.board !== undefined && withoutEnv.board !== undefined);
		await createBoard(fromEnv.board)("GET", "/me");
		await createBoard(withoutEnv.board)("GET", "/me");
		assert.deepEqual(
			board.seen.map((seen) => seen.authorization),
			["Bearer token-from-env", "Bearer token-from-file"],
		);
	} finally {
		await board.close();
	}
});

test("a tool write that meets one 409 task changed succeeds on the retry, and two in a row reach the tool as an error", async () => {
	const once = await fakeBoard((_seen, count) => (count === 1 ? { status: 409, body: { error: "task changed since you read it" } } : { status: 200, body: { id: "c-1" } }));
	try {
		const result = await toolsOn(once)("board_comment", { task: "K-1", text: "xong" }, "call-409");
		assert.equal(result.isError, false, result.output[0]?.text);
		assert.equal(result.output[0]?.text, '{"id":"c-1"}');
		assert.equal(once.seen.length, 2);
		assert.equal(once.seen[0]?.body, once.seen[1]?.body, "the retry sends the same body and request_id");
	} finally {
		await once.close();
	}
	const twice = await fakeBoard(() => ({ status: 409, body: { error: "task changed" } }));
	try {
		const result = await toolsOn(twice)("board_update", { task: "K-1", status: "progress" });
		assert.equal(result.isError, true);
		assert.equal(result.output[0]?.text, "board call failed: 409: task changed");
		assert.equal(twice.seen.length, 2);
	} finally {
		await twice.close();
	}
	const other = await fakeBoard(() => ({ status: 409, body: { error: "request_id record was deleted" } }));
	try {
		const result = await toolsOn(other)("board_comment", { task: "K-1", text: "xong" });
		assert.equal(result.output[0]?.text, "board call failed: 409: request_id record was deleted");
		assert.equal(other.seen.length, 1, "a 409 that is not task changed is not retried");
	} finally {
		await other.close();
	}
});

test("a 401 or 500 reaches the tool result as status and error, with the token redacted out of it", async () => {
	for (const [status, error] of [
		[401, `invalid token ${BOARD_TOKEN}`],
		[500, `internal error while hashing Bearer ${BOARD_TOKEN}`],
	] as const) {
		const board = await fakeBoard(() => ({ status, body: { error } }));
		try {
			const result = await toolsOn(board)("board_get", { task: "K-1" });
			const text = result.output[0]?.text ?? "";
			assert.equal(result.isError, true);
			assert.equal(text, `board call failed: ${status}: ${error.replace(BOARD_TOKEN, "[redacted]")}`);
			assert.ok(!text.includes(BOARD_TOKEN));
			assert.equal(board.seen.length, 1, `a ${status} is not retried`);
		} finally {
			await board.close();
		}
	}
});

test("two runs of each request_id write with one tool call id send one request_id, and another call id sends another", async () => {
	const board = await fakeBoard();
	try {
		const run = toolsOn(board);
		const writes: [string, Record<string, unknown>][] = [
			["board_comment", { task: "K-1", text: "xong" }],
			["board_finish", { task: "K-1", evidence: "docs/x.md" }],
			["board_create", { project: "p", title: "nhắc việc" }],
			["board_chat", { text: "chọn A hay B?" }],
		];
		for (const [name, args] of writes) {
			await run(name, args, `same-${name}`);
			await run(name, args, `same-${name}`);
			await run(name, args, `other-${name}`);
		}
		const ids = board.seen.map((seen) => body(seen)?.request_id);
		for (const [index, [name]] of writes.entries()) {
			const [first, second, third] = ids.slice(index * 3, index * 3 + 3);
			assert.equal(first, boardRequestId(`same-${name}`), name);
			assert.equal(second, first, `${name} sends the same request_id on the second run`);
			assert.notEqual(third, first, `${name} sends a new request_id for a new call id`);
			assert.match(String(first), /^wd-[0-9a-f]{16}$/);
		}
		const lengths = ids.map((id) => String(id).length);
		assert.ok(lengths.every((length) => length >= 1 && length <= 80), "request_id fits the board's 1-80 characters");
	} finally {
		await board.close();
	}
});
