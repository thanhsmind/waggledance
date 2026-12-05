import { createHash } from "node:crypto";
import { mkdirSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";
import { parseArgs } from "node:util";
import { type NewSpoolRow, Spool, type SpoolRow } from "./spool.ts";

export type CliResult = { readonly code: number; readonly stdout: string };

export type CliEnv = {
	readonly env: Readonly<Record<string, string | undefined>>;
	readonly pollMs?: number;
};

const DEFAULT_WAIT_SECS = 840;
const DEFAULT_POLL_MS = 200;
const TAG = /\[waggledance#([^\s\]]+) #(\d+)\]/;
const SOURCES = ["main", "board"] as const;

class UsageError extends Error {}

export type WakeTag = { readonly corr: string; readonly seq: number };

export function parseTag(frame: string): WakeTag | undefined {
	const match = TAG.exec(frame);
	if (match === null) return undefined;
	return { corr: match[1] as string, seq: Number(match[2]) };
}

export function wakeKey(tag: WakeTag, frame: string): string {
	return `inbox-${tag.seq}-${createHash("sha256").update(frame).digest("hex").slice(0, 12)}`;
}

export function wdHome(env: CliEnv["env"]): string {
	const home = env.WD_HOME;
	return home === undefined || home === "" ? join(homedir(), ".waggledance", "wd") : home;
}

function waitMs(env: CliEnv["env"]): number {
	const raw = env.WD_AGENT_WAIT_SECS;
	if (raw === undefined || raw === "") return DEFAULT_WAIT_SECS * 1000;
	const secs = Number(raw);
	if (!Number.isFinite(secs) || secs <= 0) throw new UsageError("WD_AGENT_WAIT_SECS must be a positive number");
	return secs * 1000;
}

function failure(message: string): CliResult {
	return { code: 1, stdout: `${JSON.stringify({ status: "error", error: message })}\n` };
}

function joinReplyTo(args: string[]): string[] {
	const out: string[] = [];
	for (let at = 0; at < args.length; at++) {
		const arg = args[at] as string;
		const next = args[at + 1];
		if (arg === "--reply-to" && next !== undefined && next.startsWith("-")) {
			out.push(`--reply-to=${next}`);
			at++;
		} else out.push(arg);
	}
	return out;
}

function parse<T extends Record<string, { type: "string" | "boolean" }>>(args: string[], options: T) {
	try {
		return parseArgs({ args, options, strict: true, allowPositionals: false }).values;
	} catch (error) {
		throw new UsageError(error instanceof Error ? error.message : String(error));
	}
}

type Outcome = { readonly kind: "done"; readonly row: SpoolRow } | { readonly kind: "failed"; readonly row: SpoolRow } | { readonly kind: "timeout" };

async function waitForRow(spool: Spool, key: string, limitMs: number, pollMs: number): Promise<Outcome> {
	const deadline = Date.now() + limitMs;
	for (;;) {
		const row = spool.get(key);
		if (row?.status === "done") return { kind: "done", row };
		if (row?.status === "failed") return { kind: "failed", row };
		if (Date.now() >= deadline) return { kind: "timeout" };
		await new Promise((resolve) => setTimeout(resolve, pollMs));
	}
}

function openSpool(env: CliEnv["env"]): Spool {
	const home = wdHome(env);
	mkdirSync(home, { recursive: true, mode: 0o700 });
	return Spool.open(join(home, "spool.db"));
}

function settled(outcome: Outcome, key: string, limitMs: number, onDone: (row: SpoolRow) => string): CliResult {
	if (outcome.kind === "done") return { code: 0, stdout: onDone(outcome.row) };
	if (outcome.kind === "failed") return failure(`run of ${key} failed: ${outcome.row.result ?? "no reason recorded"}`);
	return failure(`run of ${key} did not end within ${Math.round(limitMs / 1000)} seconds`);
}

export async function runAgent(args: string[], cli: CliEnv): Promise<CliResult> {
	const values = parse(joinReplyTo(args), {
		agent: { type: "string" },
		message: { type: "string" },
		deliver: { type: "boolean" },
		channel: { type: "string" },
		json: { type: "boolean" },
		"reply-to": { type: "string" },
	});
	const frame = values.message;
	if (frame === undefined || frame === "") throw new UsageError("--message is required");
	const tag = parseTag(frame);
	if (tag === undefined) return failure("frame carries no [waggledance#<corr> #<seq>] tag");
	const limitMs = waitMs(cli.env);
	const deliver = values.deliver === true && values.channel === "telegram";
	const key = wakeKey(tag, frame);
	const spool = openSpool(cli.env);
	try {
		const row: NewSpoolRow = { key, source: "wake", text: frame, deliver, conversation: deliver ? "owner" : "ops" };
		if (!spool.insert(row)) spool.retryFailed(key);
		const outcome = await waitForRow(spool, key, limitMs, cli.pollMs ?? DEFAULT_POLL_MS);
		return settled(outcome, key, limitMs, () => `${JSON.stringify({ status: "ok" })}\n`);
	} finally {
		spool.close();
	}
}

export async function runSubmit(args: string[], text: string, cli: CliEnv): Promise<CliResult> {
	const values = parse(args, {
		key: { type: "string" },
		source: { type: "string" },
		deliver: { type: "boolean" },
		wait: { type: "boolean" },
	});
	const key = values.key;
	if (key === undefined || key === "") throw new UsageError("--key is required");
	const source = SOURCES.find((name) => name === values.source);
	if (source === undefined) throw new UsageError(`--source must be one of ${SOURCES.join(", ")}`);
	if (text.trim() === "") throw new UsageError("text on stdin is required");
	const limitMs = waitMs(cli.env);
	const deliver = values.deliver === true;
	const spool = openSpool(cli.env);
	try {
		spool.insert({ key, source, text, deliver, conversation: deliver ? "owner" : "ops" });
		if (values.wait !== true) return { code: 0, stdout: `${JSON.stringify({ status: "queued" })}\n` };
		let outcome = await waitForRow(spool, key, limitMs, cli.pollMs ?? DEFAULT_POLL_MS);
		if (outcome.kind === "timeout" && source === "board" && !spool.abandon(key)) {
			const row = spool.get(key);
			if (row?.status === "done") outcome = { kind: "done", row };
			else if (row?.status === "failed") outcome = { kind: "failed", row };
		}
		return settled(outcome, key, limitMs, (done) => `${done.result ?? ""}\n`);
	} finally {
		spool.close();
	}
}

export async function runCli(argv: string[], readStdin: () => Promise<string>, cli: CliEnv): Promise<CliResult> {
	const [verb, ...rest] = argv;
	try {
		if (verb === "agent") return await runAgent(rest, cli);
		if (verb === "submit") return await runSubmit(rest, await readStdin(), cli);
		throw new UsageError("usage: wd agent --agent <id> --message <frame> ... | wd submit --key <key> --source <main|board> [--deliver] [--wait]");
	} catch (error) {
		return failure(error instanceof Error ? error.message : String(error));
	}
}
