import type { FauxResponseStep } from "@earendil-works/pi-ai/providers/faux";
import type { SubmissionId } from "@earendil-works/pi-durable";
import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, writeFileSync } from "node:fs";
import { createServer, type ServerResponse } from "node:http";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { type BoardCall, createBoard } from "../../src/board.ts";
import { context, openWdHarness } from "../../src/harness.ts";
import { Spool } from "../../src/spool.ts";
import { fakeModel } from "../support.ts";

export const BOARD_TOKEN = "scratch-board-token-7f3a91";

export type BoardSeen = {
	readonly method: string;
	readonly url: string;
	readonly authorization: string | undefined;
	readonly contentType: string | undefined;
	readonly body: string;
};

export type BoardReply = { readonly status: number; readonly body: unknown } | { readonly status: number; readonly raw: string } | "hold";

export async function fakeBoard(reply: (seen: BoardSeen, count: number) => BoardReply = () => ({ status: 200, body: {} })) {
	const seen: BoardSeen[] = [];
	const held: ServerResponse[] = [];
	let answer = reply;
	const server = createServer(async (request, response) => {
		let body = "";
		for await (const chunk of request) body += chunk;
		const entry: BoardSeen = {
			method: request.method ?? "",
			url: request.url ?? "",
			authorization: request.headers.authorization,
			contentType: request.headers["content-type"],
			body,
		};
		seen.push(entry);
		const out = answer(entry, seen.length);
		if (out === "hold") return void held.push(response);
		const text = "raw" in out ? out.raw : JSON.stringify(out.body);
		response.writeHead(out.status, { "content-type": "raw" in out ? "text/plain" : "application/json" });
		response.end(text);
	});
	await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
	const address = server.address();
	assert.ok(address !== null && typeof address === "object");
	return {
		seen,
		url: `http://127.0.0.1:${address.port}`,
		answerWith: (next: typeof reply) => {
			answer = next;
		},
		close: () =>
			new Promise<void>((resolve) => {
				for (const response of held) response.destroy();
				server.closeAllConnections();
				server.close(() => resolve());
			}),
	};
}

export type FakeBoard = Awaited<ReturnType<typeof fakeBoard>>;

export function scratchTokenFile(text = `${BOARD_TOKEN}\n`): string {
	const path = join(mkdtempSync(join(tmpdir(), "wd-board-token-")), "wd.token");
	writeFileSync(path, text, { mode: 0o600 });
	return path;
}

export const missingTokenFile = () => join(mkdtempSync(join(tmpdir(), "wd-board-none-")), "wd.token");

export function boardOn(url: string, tokenFile: string): BoardCall {
	return createBoard({ url, token: undefined, tokenFile });
}

export async function openBoardWd(home: string, steps: FauxResponseStep[], board: BoardCall) {
	mkdirSync(home, { recursive: true });
	const { models, faux } = fakeModel(steps);
	const spool = Spool.open(join(home, "spool.db"));
	const reports: string[] = [];
	const wd = await openWdHarness({
		home,
		model: "openai/gpt-6-astra",
		models,
		spool,
		board,
		waggledance: async () => assert.fail("no waggledance call in a board test"),
		onFailure: (error) => reports.push(`failure ${String(error)}`),
		onReport: (kind) => reports.push(kind),
	});
	return {
		faux,
		reports,
		ask: async (text: string, requestId: string) => {
			const submitted = await wd.owner.submit({ type: "input", content: text, requestId }, context);
			const submission = await wd.harness.submission(Number(submitted.id) as SubmissionId, context);
			assert.ok(submission !== undefined, "the submission exists");
			return submission.wait(context);
		},
		close: async () => {
			await wd.close();
			spool.close();
		},
	};
}
