import assert from "node:assert/strict";
import { createServer, type IncomingMessage } from "node:http";
import { mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { BoardError, BoardNotConfigured, createBoard } from "../src/board.ts";
import { loadConfig } from "../src/config.ts";
import { createLogger } from "../src/log.ts";
import { WD_PROMPT } from "../src/prompt.ts";
import { boardRequestId, createBoardTools } from "../src/tools/board.ts";

const SCRATCH_TOKEN = "scratch-board-token-0001";

type Seen = { method: string; url: string; authorization: string | undefined; contentType: string | undefined; body: string };

async function boardServer(reply: (seen: Seen, count: number) => { status: number; body: unknown }) {
	const seen: Seen[] = [];
	const server = createServer(async (request: IncomingMessage, response) => {
		let body = "";
		for await (const chunk of request) body += chunk;
		const entry = {
			method: request.method ?? "",
			url: request.url ?? "",
			authorization: request.headers.authorization,
			contentType: request.headers["content-type"],
			body,
		};
		seen.push(entry);
		const out = reply(entry, seen.length);
		response.writeHead(out.status, { "content-type": "application/json" });
		response.end(JSON.stringify(out.body));
	});
	await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
	const address = server.address() as { port: number };
	return { seen, url: `http://127.0.0.1:${address.port}`, close: () => new Promise<void>((resolve) => server.close(() => resolve())) };
}

function tokenFile(text: string): string {
	const path = join(mkdtempSync(join(tmpdir(), "wd-board-")), "wd.token");
	writeFileSync(path, text);
	return path;
}

const NO_FILE = join(tmpdir(), "wd-board-no-such-token");

test("a board call sends bearer auth and json to /api/v1, with the token read from the file and trimmed", async () => {
	const server = await boardServer(() => ({ status: 200, body: { member: "wd" } }));
	try {
		const board = createBoard({ url: server.url, token: undefined, tokenFile: tokenFile(`${SCRATCH_TOKEN}\n`) });
		assert.deepEqual(await board("GET", "/inbox", { since: "123", for: "me", empty: "" }), { member: "wd" });
		await board("POST", "/chat", { text: "hi" });
		assert.equal(server.seen[0]?.url, "/api/v1/inbox?since=123&for=me");
		assert.equal(server.seen[0]?.authorization, `Bearer ${SCRATCH_TOKEN}`);
		assert.equal(server.seen[0]?.contentType, "application/json");
		assert.equal(server.seen[1]?.method, "POST");
		assert.equal(server.seen[1]?.url, "/api/v1/chat");
		assert.equal(server.seen[1]?.body, '{"text":"hi"}');
	} finally {
		await server.close();
	}
});

test("TASKBOARD_TOKEN in settings wins over the token file", async () => {
	const server = await boardServer(() => ({ status: 200, body: {} }));
	try {
		const board = createBoard({ url: server.url, token: "from-env", tokenFile: tokenFile("from-file") });
		await board("GET", "/me");
		assert.equal(server.seen[0]?.authorization, "Bearer from-env");
	} finally {
		await server.close();
	}
});

test("a 409 starting with task changed is retried once; a second one is an error", async () => {
	const server = await boardServer((_seen, count) =>
		count === 1 ? { status: 409, body: { error: "task changed, reread" } } : { status: 200, body: { ok: true } },
	);
	try {
		const board = createBoard({ url: server.url, token: SCRATCH_TOKEN, tokenFile: NO_FILE });
		assert.deepEqual(await board("PATCH", "/tasks/K-1", { status: "progress" }), { ok: true });
		assert.equal(server.seen.length, 2);
	} finally {
		await server.close();
	}
	const always = await boardServer(() => ({ status: 409, body: { error: "task changed" } }));
	try {
		const board = createBoard({ url: always.url, token: SCRATCH_TOKEN, tokenFile: NO_FILE });
		await assert.rejects(board("PATCH", "/tasks/K-1", {}), /^Error: 409: task changed$/);
		assert.equal(always.seen.length, 2);
	} finally {
		await always.close();
	}
});

test("another non-2xx is a status-and-error message that never carries the token", async () => {
	const server = await boardServer(() => ({ status: 403, body: { error: `no access for ${SCRATCH_TOKEN}` } }));
	try {
		const board = createBoard({ url: server.url, token: SCRATCH_TOKEN, tokenFile: NO_FILE });
		await assert.rejects(board("GET", "/tasks"), (error: unknown) => {
			assert.ok(error instanceof BoardError);
			assert.equal(error.status, 403);
			assert.equal(error.message, "403: no access for [redacted]");
			return true;
		});
		assert.equal(server.seen.length, 1);
	} finally {
		await server.close();
	}
});

test("a missing token is a typed error and board tools show board is not configured", async () => {
	const board = createBoard({ url: "http://127.0.0.1:1", token: undefined, tokenFile: NO_FILE });
	await assert.rejects(board("GET", "/me"), BoardNotConfigured);
	const me = createBoardTools(board).find((tool) => tool.name === "board_me");
	assert.ok(me !== undefined);
	const result = (await me.execute({}, { callId: "c1" } as never)) as { output: { text: string }[]; isError: boolean };
	assert.equal(result.isError, true);
	assert.equal(result.output[0]?.text, "board is not configured");
});

test("every board tool exists, there is no react tool, and only the request_id tools and reads are replay safe", () => {
	const tools = createBoardTools(async () => ({}));
	assert.deepEqual(
		tools.map((tool) => tool.name),
		[
			"board_me",
			"board_standard",
			"board_inbox",
			"board_list",
			"board_get",
			"board_update",
			"board_comment",
			"board_subtasks",
			"board_finish",
			"board_create",
			"board_chat",
		],
	);
	const unsafe = tools.filter((tool) => tool.replay !== "safe").map((tool) => tool.name);
	assert.deepEqual(unsafe, ["board_update", "board_subtasks"]);
});

test("a board write derives its request_id from the tool call id", async () => {
	const calls: { method: string; route: string; payload: Record<string, unknown> | undefined }[] = [];
	const tools = createBoardTools(async (method, route, payload) => {
		calls.push({ method, route, payload });
		return {};
	});
	const run = (name: string, args: Record<string, unknown>, callId: string) =>
		tools.find((tool) => tool.name === name)?.execute(args as never, { callId } as never);
	await run("board_comment", { task: "K 1", text: "xong" }, "call-a");
	await run("board_comment", { task: "K 1", text: "xong" }, "call-a");
	await run("board_finish", { task: "K-1", evidence: "docs/x.md" }, "call-b");
	await run("board_create", { project: "p", title: "t" }, "call-c");
	await run("board_chat", { text: "chọn A hay B", task: "K-1" }, "call-d");
	const expected = (id: string) => boardRequestId(id);
	assert.match(boardRequestId("call-a"), /^wd-[0-9a-f]{16}$/);
	assert.deepEqual(calls.map((call) => [call.method, call.route, call.payload?.request_id]), [
		["POST", "/tasks/K%201/comments", expected("call-a")],
		["POST", "/tasks/K%201/comments", expected("call-a")],
		["POST", "/tasks/K-1/finish", expected("call-b")],
		["POST", "/tasks", expected("call-c")],
		["POST", "/chat", expected("call-d")],
	]);
	assert.deepEqual(calls[2]?.payload, { evidence: "docs/x.md", request_id: expected("call-b") });
});

test("subtasks add with titles and check off with done and a note", async () => {
	const calls: { method: string; route: string; payload: Record<string, unknown> | undefined }[] = [];
	const tools = createBoardTools(async (method, route, payload) => {
		calls.push({ method, route, payload });
		return {};
	});
	const subtasks = tools.find((tool) => tool.name === "board_subtasks");
	await subtasks?.execute({ task: "K-1", titles: ["[SUB-01] a"] } as never, { callId: "x" } as never);
	await subtasks?.execute({ task: "K-1", subtask: "S-1", done: true, note: "ok" } as never, { callId: "y" } as never);
	assert.deepEqual(calls, [
		{ method: "POST", route: "/tasks/K-1/subtasks", payload: { titles: ["[SUB-01] a"] } },
		{ method: "PATCH", route: "/tasks/K-1/subtasks/S-1", payload: { done: true, note: "ok" } },
	]);
});

test("loadConfig keeps the board settings optional and reads them from env, then the env file", () => {
	const dir = mkdtempSync(join(tmpdir(), "wd-board-config-"));
	const file = join(dir, "wd.env");
	const base = ["WD_TELEGRAM_TOKEN=t", "WD_OWNER_CHAT_ID=42", "OPENAI_API_KEY=k"];
	writeFileSync(file, base.join("\n"));
	const plain = loadConfig({ WD_ENV_FILE: file }, { repoRoot: undefined });
	assert.equal(plain.board?.url, "http://127.0.0.1:8790");
	assert.equal(plain.board?.token, undefined);
	assert.match(plain.board?.tokenFile ?? "", /\.config[/\\]work-gogl-be[/\\]agents[/\\]wd\.token$/);
	writeFileSync(file, [...base, "TASKBOARD_URL=http://board.test:1", "TASKBOARD_TOKEN=file-token"].join("\n"));
	const fromFile = loadConfig({ WD_ENV_FILE: file }, { repoRoot: undefined });
	assert.equal(fromFile.board?.url, "http://board.test:1");
	assert.equal(fromFile.board?.token, "file-token");
	const fromEnv = loadConfig({ WD_ENV_FILE: file, TASKBOARD_TOKEN: "env-token", TASKBOARD_TOKEN_FILE: "/x/y" }, { repoRoot: undefined });
	assert.equal(fromEnv.board?.token, "env-token");
	assert.equal(fromEnv.board?.tokenFile, "/x/y");
});

test("the prompt carries the board rules and keeps the waggledance board frame rule", () => {
	for (const needle of [
		"thiếu:",
		"đóng:",
		"board_finish",
		"blocked_by",
		"Anh Thành nhắn trong trang Chat của board",
		"board_comment",
		"board_chat",
		"Never react",
		"[Bug]",
		"board (bảng việc)",
	]) {
		assert.ok(WD_PROMPT.includes(needle), `the prompt names ${needle}`);
	}
	for (const absent of ["ask_user_question", "show_adaptive_ui"]) assert.ok(!WD_PROMPT.includes(absent), `the prompt does not name ${absent}`);
});

test("a token read from the token file joins the logger's redaction list before any line is logged", async () => {
	const board = await boardServer(() => ({ status: 200, body: {} }));
	try {
		const lines: string[] = [];
		const log = createLogger([], (line) => lines.push(line));
		const call = createBoard(
			{ url: board.url, token: undefined, tokenFile: tokenFile(`${SCRATCH_TOKEN}\n`) },
			{ onToken: log.hide },
		);
		await call("GET", "/me");
		log(`board said ${SCRATCH_TOKEN}`);
		assert.deepEqual(lines, ["board said [redacted]"]);
	} finally {
		await board.close();
	}
});
