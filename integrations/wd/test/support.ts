import { BACKGROUND_CONTEXT } from "@earendil-works/chord/context";
import { createModels } from "@earendil-works/pi-ai/models";
import { fauxAssistantMessage, fauxProvider, type FauxResponseStep } from "@earendil-works/pi-ai/providers/faux";
import { createRegistry, type ConversationId, Harness, type SubmissionRecord } from "@earendil-works/pi-durable";
import { openNodeSqliteStorage } from "@earendil-works/pi-durable/storage/sqlite/node";
import assert from "node:assert/strict";
import { type ChildProcess, spawn } from "node:child_process";
import { mkdtempSync, writeFileSync } from "node:fs";
import { createServer, type ServerResponse } from "node:http";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import type { Config } from "../src/config.ts";
import { wdExtension } from "../src/harness.ts";
import { createLogger } from "../src/log.ts";
import { Spool } from "../src/spool.ts";

export const PACKAGE_DIR = dirname(import.meta.dirname);
export const TOKEN = "tok-secret-1";
export const OWNER = "42";
export const API_KEY = "sk-secret-2";

export type Update = { update_id: number; message?: object };
export type Sent = { method: string; body: Record<string, unknown> };
export type SendReply = "ok" | "fail" | "hold";

export async function fakeTelegram(
	initial: Update[],
	options: {
		batch?: number;
		pollError?: string;
		sendError?: string;
		onSend?: (text: string, index: number) => SendReply;
	} = {},
) {
	const updates = [...initial];
	const sent: Sent[] = [];
	const polls: (number | undefined)[] = [];
	const held: ServerResponse[] = [];
	let sends = 0;
	const server = createServer((req, res) => {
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
				if (options.pollError !== undefined) {
					res.statusCode = 409;
					return void res.end(JSON.stringify({ ok: false, description: options.pollError }));
				}
				const fresh = updates
					.filter((update) => offset === undefined || update.update_id >= offset)
					.slice(0, options.batch ?? 100);
				if (fresh.length > 0) return void res.end(JSON.stringify({ ok: true, result: fresh }));
				setTimeout(() => res.end(JSON.stringify({ ok: true, result: [] })), 30);
				return;
			}
			sent.push({ method, body });
			if (method === "sendMessage" && options.onSend !== undefined) {
				const reply = options.onSend(body.text as string, sends++);
				if (reply === "hold") return void held.push(res);
				if (reply === "fail") {
					res.statusCode = 500;
					return void res.end(JSON.stringify({ ok: false, description: options.sendError ?? "Internal Server Error" }));
				}
			}
			res.end(JSON.stringify({ ok: true, result: true }));
		});
	});
	await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
	const address = server.address();
	assert.ok(address !== null && typeof address === "object");
	return {
		api: `http://127.0.0.1:${address.port}`,
		updates,
		sent,
		polls,
		texts: () => sent.filter((entry) => entry.method === "sendMessage").map((entry) => entry.body.text as string),
		close: () =>
			new Promise<void>((resolve) => {
				for (const res of held) res.destroy();
				server.closeAllConnections();
				server.close(() => resolve());
			}),
	};
}

export type FakeTelegram = Awaited<ReturnType<typeof fakeTelegram>>;

export function fakeModel(replies: FauxResponseStep[] | string[]) {
	const faux = fauxProvider({ provider: "openai", models: [{ id: "gpt-6-astra" }] });
	faux.setResponses(replies.map((reply) => (typeof reply === "string" ? fauxAssistantMessage(reply) : reply)));
	const models = createModels();
	models.setProvider(faux.provider);
	return { models, faux };
}

export function config(home: string, api: string): Config {
	return {
		telegramToken: TOKEN,
		ownerChatId: OWNER,
		openaiApiKey: API_KEY,
		hiveApiKey: undefined,
		home,
		model: "openai/gpt-6-astra",
		telegramApi: api,
	};
}

export const timing = { drainMs: 20, pollSeconds: 0, retryDelayMs: 10, typingMs: 1000 };

export async function until(check: () => boolean, what: string, ms = 8000) {
	const deadline = Date.now() + ms;
	while (!check()) {
		if (Date.now() > deadline) assert.fail(`timed out waiting for ${what}`);
		await new Promise((resolve) => setTimeout(resolve, 20));
	}
}

export const message = (id: number, chat: number | string, text?: string) => ({
	update_id: id,
	message: { chat: { id: Number(chat) }, ...(text === undefined ? {} : { text }) },
});

export function collectLog(secrets: string[] = [TOKEN, API_KEY, OWNER]) {
	const lines: string[] = [];
	return { lines, log: createLogger(secrets, (line) => lines.push(line)) };
}

export const tempHome = () => mkdtempSync(join(tmpdir(), "wd-app-"));

export function envFile(lines: string[]): string {
	const path = join(mkdtempSync(join(tmpdir(), "wd-env-")), "wd.env");
	writeFileSync(path, lines.join("\n"));
	return path;
}

export function lastUserText(context: { messages: readonly { role: string; content: unknown }[] }): string {
	const user = context.messages.filter((entry) => entry.role === "user").at(-1);
	if (user === undefined) return "";
	if (typeof user.content === "string") return user.content;
	return (user.content as { type: string; text?: string }[])
		.flatMap((block) => (block.type === "text" && block.text !== undefined ? [block.text] : []))
		.join("");
}

export function withSpool<T>(home: string, read: (spool: Spool) => T): T {
	const spool = Spool.open(join(home, "spool.db"));
	try {
		return read(spool);
	} finally {
		spool.close();
	}
}

export async function piSubmissions(home: string): Promise<SubmissionRecord[]> {
	const storage = await openNodeSqliteStorage(join(home, "pi.sqlite"));
	try {
		const page = await storage.scanSubmissions({}, 1000, undefined, BACKGROUND_CONTEXT);
		return [...page.items];
	} finally {
		await storage.close(BACKGROUND_CONTEXT);
	}
}

export async function conversationUsage(home: string, conversationId: number) {
	const registry = createRegistry();
	registry.install(
		wdExtension(
			async () => assert.fail("no tool runs in a read-only view"),
			() => "session",
		),
	);
	const storage = await openNodeSqliteStorage(join(home, "pi.sqlite"));
	const harness = await Harness.open(
		storage,
		{ models: createModels(), registry, readOnly: true },
		BACKGROUND_CONTEXT,
	);
	try {
		const conversation = await harness.conversation(conversationId as ConversationId, BACKGROUND_CONTEXT);
		assert.ok(conversation, "the conversation exists");
		const watch = await conversation.watch(BACKGROUND_CONTEXT);
		const usage = watch.value.docs["pi.usage"];
		await watch.stop();
		return usage;
	} finally {
		await harness.close(BACKGROUND_CONTEXT);
	}
}

export type WdChild = {
	readonly child: ChildProcess;
	readonly stdout: string[];
	readonly stderr: string[];
	readonly exited: Promise<number | null>;
};

export function spawnTs(script: string, args: string[], env: Record<string, string>): WdChild {
	const child = spawn(process.execPath, ["--experimental-strip-types", "--no-warnings", script, ...args], {
		cwd: PACKAGE_DIR,
		env: { PATH: process.env.PATH ?? "", HOME: process.env.HOME ?? tmpdir(), ...env },
		stdio: ["ignore", "pipe", "pipe"],
	});
	const stdout: string[] = [];
	const stderr: string[] = [];
	const collect = (into: string[]) => {
		let buffer = "";
		return (chunk: Buffer) => {
			buffer += chunk.toString();
			const lines = buffer.split("\n");
			buffer = lines.pop() ?? "";
			into.push(...lines);
		};
	};
	child.stdout?.on("data", collect(stdout));
	child.stderr?.on("data", collect(stderr));
	const exited = new Promise<number | null>((resolve) => child.on("exit", (code) => resolve(code)));
	return { child, stdout, stderr, exited };
}

export function spawnWd(home: string, api: string, mode: string, reply = ""): WdChild {
	const env = envFile([`WD_TELEGRAM_TOKEN=${TOKEN}`, `WD_OWNER_CHAT_ID=${OWNER}`, `OPENAI_API_KEY=${API_KEY}`]);
	return spawnTs(join(PACKAGE_DIR, "test", "fixtures", "wd-process.ts"), [], {
		WD_ENV_FILE: env,
		WD_HOME: home,
		WD_TELEGRAM_API: api,
		WD_TEST_MODE: mode,
		WD_TEST_REPLY: reply,
	});
}

export async function kill(wd: WdChild): Promise<void> {
	wd.child.kill("SIGKILL");
	await wd.exited;
}
