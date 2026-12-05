import { fauxAssistantMessage } from "@earendil-works/pi-ai/providers/faux";
import assert from "node:assert/strict";
import { mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { boardRequestId } from "../../src/tools/board.ts";
import { kill, spawnTs, until } from "../support.ts";
import { boardOn, fakeBoard, openBoardWd, scratchTokenFile } from "./fake.ts";

type Seen = { isError: boolean; text: string };

async function crashThenReopen(tool: string, args: Record<string, unknown>) {
	const root = mkdtempSync(join(tmpdir(), "wd-board-replay-"));
	const home = join(root, "wd");
	const tokenFile = scratchTokenFile();
	const callId = `call-crash-${tool}`;
	const requestId = `crash-${tool}#1`;
	const board = await fakeBoard(() => "hold");
	try {
		const child = spawnTs(join(import.meta.dirname, "fixtures", "crash-in-board.ts"), [], {
			WD_HOME: home,
			WD_BOARD_URL: board.url,
			WD_TOKEN_FILE: tokenFile,
			WD_TOOL: tool,
			WD_ARGS: JSON.stringify(args),
			WD_CALL_ID: callId,
			WD_REQUEST_ID: requestId,
			WD_TEXT: `call ${tool}`,
		});
		try {
			await until(() => board.seen.length === 1 || child.child.exitCode !== null, `the ${tool} request to reach the board`, 30000);
		} finally {
			await kill(child);
		}
		assert.equal(board.seen.length, 1, `the crash child sent its ${tool} request: ${child.stderr.join("\n")}`);
		board.answerWith(() => ({ status: 200, body: { ok: true } }));
		const seen: Seen[] = [];
		const wd = await openBoardWd(
			home,
			[
				(transcript) => {
					const result = transcript.messages.filter((entry) => entry.role === "toolResult").at(-1);
					const text = result?.content.flatMap((block) => (block.type === "text" ? [block.text] : [])).join("") ?? "";
					seen.push({ isError: result?.isError ?? true, text });
					return fauxAssistantMessage(text);
				},
			],
			boardOn(board.url, tokenFile),
		);
		try {
			const settled = await wd.ask("call again", requestId);
			assert.equal(settled.status, "done", `the reopened run answers: ${JSON.stringify(settled)} ${wd.reports.join(",")}`);
		} finally {
			await wd.close();
		}
		assert.equal(seen.length, 1, "the model saw one tool result after the reopen");
		return { seen: seen[0] as Seen, requests: board.seen.map((entry) => ({ ...entry })), callId };
	} finally {
		await board.close();
	}
}

const writes: [string, Record<string, unknown>][] = [
	["board_comment", { task: "K-1", text: "bằng chứng: docs/x.md" }],
	["board_finish", { task: "K-1", evidence: "docs/x.md" }],
	["board_create", { project: "p", title: "nhắc việc" }],
	["board_chat", { text: "chọn A hay B?", task: "K-1" }],
];

for (const [tool, args] of writes) {
	test(`${tool} cut off by a crash reruns on reopen with the same request_id`, async (t) => {
		const { seen, requests, callId } = await crashThenReopen(tool, args);
		t.diagnostic(`pi-durable after a crash in ${tool}: ${requests.length === 1 ? "interrupted" : "reran"}; model saw: ${seen.text}`);
		assert.equal(requests.length, 2, "the reopen sent the write again");
		const [first, second] = requests;
		assert.equal(second?.url, first?.url);
		assert.equal(second?.body, first?.body, "the rerun sends the same body");
		assert.equal((JSON.parse(first?.body ?? "{}") as { request_id?: string }).request_id, boardRequestId(callId));
		assert.deepEqual(seen, { isError: false, text: '{"ok":true}' });
	});
}

for (const [tool, args] of [
	["board_update", { task: "K-1", status: "progress" }],
	["board_subtasks", { task: "K-1", titles: ["[SUB-01] a"] }],
] as const) {
	test(`${tool} cut off by a crash is not rerun on reopen: the model sees interrupted`, async (t) => {
		const { seen, requests } = await crashThenReopen(tool, args);
		t.diagnostic(`pi-durable after a crash in ${tool}: ${requests.length === 1 ? "interrupted" : "reran"}; model saw: ${seen.text}`);
		assert.equal(requests.length, 1, "the write went out once");
		assert.equal(seen.isError, true);
		assert.match(seen.text, /interrupt/i);
	});
}
