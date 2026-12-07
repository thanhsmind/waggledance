import type { Models } from "@earendil-works/pi-ai/models";
import { createHash } from "node:crypto";
import { existsSync, mkdirSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";
import { createInterface } from "node:readline/promises";
import { Writable } from "node:stream";
import { parseArgs } from "node:util";
import { type Child, Children } from "./children.ts";
import { DEFAULT_MODEL, providerOf } from "./config.ts";
import { heldUntil, localTime, readOutage } from "./outage.ts";
import { Schedule } from "./schedule.ts";
import { type Conversation, type NewSpoolRow, Spool, type SpoolRow } from "./spool.ts";
import { expiredOn, openMemories, runStatus } from "./status.ts";
import { everyOf, routineView, wakeView, whenOf } from "./tools/schedule.ts";

export type CliResult = { readonly code: number; readonly stdout: string };

export type CliEnv = {
	readonly env: Readonly<Record<string, string | undefined>>;
	readonly pollMs?: number;
	readonly interaction?: LoginInteraction;
};

export type LoginInteraction = Parameters<Models["login"]>[2];
type LoginEvent = Parameters<LoginInteraction["notify"]>[0];

const DEFAULT_WAIT_SECS = 840;
const DEFAULT_POLL_MS = 200;
const TAG = /\[waggledance#([^\s\]]+) #(\d+)\]/;
const SOURCES = ["main", "board"] as const;
const LANES = ["owner", "ops"] as const;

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

function parseWithPositionals<T extends Record<string, { type: "string" | "boolean" }>>(args: string[], options: T) {
	try {
		const { values, positionals } = parseArgs({ args, options, strict: true, allowPositionals: true });
		return { values, positionals };
	} catch (error) {
		throw new UsageError(error instanceof Error ? error.message : String(error));
	}
}

type Outcome =
	| { readonly kind: "done"; readonly row: SpoolRow }
	| { readonly kind: "failed"; readonly row: SpoolRow }
	| { readonly kind: "held"; readonly resumeAt: number }
	| { readonly kind: "timeout" };

async function waitForRow(spool: Spool, key: string, limitMs: number, pollMs: number): Promise<Outcome> {
	const deadline = Date.now() + limitMs;
	for (;;) {
		const row = spool.get(key);
		if (row?.status === "done") return { kind: "done", row };
		if (row?.status === "failed") return { kind: "failed", row };
		const resumeAt = heldUntil(readOutage(spool), Date.now());
		if (resumeAt !== undefined) return { kind: "held", resumeAt };
		if (Date.now() >= deadline) return { kind: "timeout" };
		await new Promise((resolve) => setTimeout(resolve, pollMs));
	}
}

function openSpool(env: CliEnv["env"]): Spool {
	const home = wdHome(env);
	mkdirSync(home, { recursive: true, mode: 0o700 });
	return Spool.open(join(home, "spool.db"));
}

function openSchedule(env: CliEnv["env"]): Schedule {
	const home = wdHome(env);
	mkdirSync(home, { recursive: true, mode: 0o700 });
	const path = join(home, "spool.db");
	Spool.open(path).close();
	return Schedule.open(path);
}

function laneOption(value: string | undefined, fallback: Conversation = "ops"): Conversation {
	if (value === undefined) return fallback;
	const lane = LANES.find((name) => name === value);
	if (lane === undefined) throw new UsageError(`--conversation must be one of ${LANES.join(", ")}`);
	return lane;
}

function required(value: string | undefined, flag: string): string {
	if (value === undefined || value.trim() === "") throw new UsageError(`${flag} is required`);
	return value;
}

function printed(value: unknown): CliResult {
	return { code: 0, stdout: `${JSON.stringify(value)}\n` };
}

export function runWake(args: string[], cli: CliEnv): CliResult {
	const values = parse(args, { note: { type: "string" }, at: { type: "string" }, in: { type: "string" }, conversation: { type: "string" } });
	const note = required(values.note, "--note");
	const conversation = laneOption(values.conversation);
	const now = Date.now();
	const when = whenOf({ at: values.at, in: values.in }, now);
	if (!when.ok) throw new UsageError(when.error);
	const schedule = openSchedule(cli.env);
	try {
		const wake = schedule.addWake({ dueAt: when.value, note, conversation, setBy: "cli" }, now);
		return printed({ status: "ok", wake: wakeView(wake, now) });
	} finally {
		schedule.close();
	}
}

export function runRoutine(args: string[], cli: CliEnv): CliResult {
	const [action, ...rest] = args;
	if (action === "add") {
		const { values, positionals } = parseWithPositionals(rest, { note: { type: "string" }, every: { type: "string" }, cron: { type: "string" }, conversation: { type: "string" }, child: { type: "boolean" } });
		const [name, ...extra] = positionals;
		if (name === undefined || extra.length > 0) throw new UsageError("routine add takes one name");
		const note = required(values.note, "--note");
		const child = values.child === true;
		const conversation = laneOption(values.conversation, child ? "owner" : "ops");
		const every = values.every === undefined ? undefined : everyOf(values.every);
		if (every !== undefined && !every.ok) throw new UsageError(every.error);
		const now = Date.now();
		const schedule = openSchedule(cli.env);
		try {
			const set = schedule.setRoutine({ name, note, conversation, ...(child ? { child } : {}), ...(every === undefined ? {} : { everyMs: every.value }), ...(values.cron === undefined ? {} : { cron: values.cron }) }, now);
			if (!set.ok) throw new UsageError(set.error);
			return printed({ status: "ok", routine: routineView(set.value, now) });
		} finally {
			schedule.close();
		}
	}
	if (action === "list") {
		parse(rest, {});
		const now = Date.now();
		const schedule = openSchedule(cli.env);
		try {
			return printed({ status: "ok", routines: schedule.listRoutines().map((routine) => routineView(routine, now)) });
		} finally {
			schedule.close();
		}
	}
	if (action === "remove") {
		const { positionals } = parseWithPositionals(rest, {});
		const [name, ...extra] = positionals;
		if (name === undefined || extra.length > 0) throw new UsageError("routine remove takes one name");
		const schedule = openSchedule(cli.env);
		try {
			return schedule.removeRoutine(name) ? printed({ status: "ok", removed: name }) : failure(`no routine named ${JSON.stringify(name)}`);
		} finally {
			schedule.close();
		}
	}
	throw new UsageError("routine needs add, list or remove");
}

const HEAD = 120;

function head(text: string | null): string | null {
	return text === null || text.length <= HEAD ? text : `${text.slice(0, HEAD)}…`;
}

function childView(child: Child) {
	return {
		id: child.id,
		parent: child.parent,
		status: child.status,
		started: new Date(child.startedAt).toISOString(),
		ended: child.endedAt === null ? null : new Date(child.endedAt).toISOString(),
		routine: child.routine,
		brief: head(child.brief),
		answer: head(child.answer),
	};
}

function openChildren(env: CliEnv["env"]): Children | undefined {
	const path = join(wdHome(env), "spool.db");
	return existsSync(path) ? Children.open(path) : undefined;
}

export function runChildren(args: string[], cli: CliEnv): CliResult {
	const [action, ...rest] = args;
	if (action !== undefined && action !== "stop") throw new UsageError("children takes no verb or stop <n>");
	const stopping = action === "stop";
	let id = 0;
	if (stopping) {
		const { positionals } = parseWithPositionals(rest, {});
		const [text, ...extra] = positionals;
		id = text !== undefined && /^\d+$/.test(text) ? Number(text) : 0;
		if (text === undefined || extra.length > 0) throw new UsageError("children stop takes one child number");
	} else parse(rest, {});
	const children = openChildren(cli.env);
	if (children === undefined) return failure(`no wd state: ${join(wdHome(cli.env), "spool.db")} does not exist`);
	try {
		if (!stopping) return printed(children.list().map(childView));
		const child = children.get(id);
		if (child === undefined) return failure(`no child ${rest[0]}`);
		if (child.status !== "working") return failure(`child ${id} is ${child.status}, not working`);
		if (!children.requestStop(id)) return failure(`child ${id} is not working`);
		return printed({ id, stop: "queued" });
	} finally {
		children.close();
	}
}

export function runMemory(args: string[], cli: CliEnv): CliResult {
	const [action, ...rest] = args;
	const store = openMemories(wdHome(cli.env));
	const now = Date.now();
	if (action === "list") {
		parse(rest, {});
		const memories = store?.list().memories ?? [];
		return printed(
			memories.map((memory) => ({
				name: memory.name,
				description: memory.description,
				source: memory.source,
				updated: memory.updated,
				expires: memory.expires ?? null,
				expired: expiredOn(memory, now),
			})),
		);
	}
	if (action === "show" || action === "forget") {
		const { positionals } = parseWithPositionals(rest, {});
		const [name, ...extra] = positionals;
		if (name === undefined || extra.length > 0) throw new UsageError(`memory ${action} takes one name`);
		const missing = () => failure(`no memory named ${JSON.stringify(name)}`);
		if (action === "show") {
			const memory = store?.read(name);
			return memory === undefined ? missing() : printed({ ...memory, expires: memory.expires ?? null, expired: expiredOn(memory, now) });
		}
		return store?.forget(name, false) === true ? printed({ status: "ok", forgotten: name }) : missing();
	}
	throw new UsageError("memory needs list, show or forget");
}

function settled(outcome: Outcome, key: string, limitMs: number, onDone: (row: SpoolRow) => string, onHeld: (resumeAt: number) => CliResult): CliResult {
	if (outcome.kind === "done") return { code: 0, stdout: onDone(outcome.row) };
	if (outcome.kind === "held") return onHeld(outcome.resumeAt);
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
		const ok = { code: 0, stdout: `${JSON.stringify({ status: "ok" })}\n` };
		return settled(outcome, key, limitMs, () => ok.stdout, () => ok);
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
		return settled(outcome, key, limitMs, (done) => `${done.result ?? ""}\n`, (resumeAt) => {
			if (source === "board") spool.abandon(key);
			return failure(`wd is holding work through a usage limit until ${localTime(resumeAt, Date.now())}; ${key} stays queued and runs then`);
		});
	} finally {
		spool.close();
	}
}

function describeEvent(event: LoginEvent): string | undefined {
	switch (event.type) {
		case "auth_url":
			return `Open this URL to sign in: ${event.url}${event.instructions === undefined ? "" : `\n${event.instructions}`}`;
		case "device_code":
			return `Open ${event.verificationUri} and enter the code ${event.userCode}`;
		case "info":
		case "progress":
			return event.message;
		default:
			return undefined;
	}
}

type LoginPrompt = Parameters<LoginInteraction["prompt"]>[0];
type SelectPrompt = Extract<LoginPrompt, { type: "select" }>;

export function chooseOption(prompt: SelectPrompt, answer: string): string | undefined {
	const typed = answer.trim();
	if (prompt.options.length === 0) return undefined;
	if (typed === "") return (prompt.options[0] as SelectPrompt["options"][number]).id;
	const numbered = /^\d+$/.test(typed) ? prompt.options[Number(typed) - 1] : undefined;
	if (numbered !== undefined) return numbered.id;
	const named = prompt.options.find((option) => option.id === typed) ?? prompt.options.find((option) => option.label.toLowerCase() === typed.toLowerCase());
	return named?.id;
}

function describePrompt(prompt: LoginPrompt): string {
	if (prompt.type !== "select") return prompt.message;
	const lines = prompt.options.map((option, at) => `  ${at + 1}) ${option.label}${option.description === undefined ? "" : ` - ${option.description}`}`);
	return `${prompt.message}\n${lines.join("\n")}\nEnter a number or id [1]:`;
}

function terminalInteraction(): LoginInteraction {
	if (!process.stdin.isTTY) throw new UsageError("wd login needs a terminal: run it in an interactive shell");
	return {
		notify(event) {
			const line = describeEvent(event);
			if (line !== undefined) process.stderr.write(`${line}\n`);
		},
		async prompt(prompt) {
			const muted = prompt.type === "secret";
			const sink = new Writable({
				write(chunk, _encoding, done) {
					if (!muted) process.stderr.write(chunk);
					done();
				},
			});
			const rl = createInterface({ input: process.stdin, output: sink, terminal: true });
			try {
				for (;;) {
					process.stderr.write(`${describePrompt(prompt)} `);
					const answer = await rl.question("", prompt.signal === undefined ? {} : { signal: prompt.signal });
					if (prompt.type === "select") {
						const id = chooseOption(prompt, answer);
						if (id !== undefined) return id;
						process.stderr.write(`Not an option: ${answer.trim()}\n`);
					} else if (prompt.type === "manual_code") return answer.trim();
					else return answer;
				}
			} finally {
				rl.close();
				if (muted) process.stderr.write("\n");
			}
		},
	};
}

export async function runLogin(args: string[], cli: CliEnv): Promise<CliResult> {
	const values = parse(args, { provider: { type: "string" } });
	const model = cli.env.WD_MODEL;
	const provider = values.provider ?? providerOf(model === undefined || model === "" ? DEFAULT_MODEL : model);
	if (provider === "hive") throw new UsageError("wd login does not apply to hive: put HIVE_API_KEY in WD_ENV_FILE instead");
	const interaction = cli.interaction ?? terminalInteraction();
	const { createWdModels, fileCredentialStore } = await import("./auth.ts");
	const models = createWdModels(fileCredentialStore(wdHome(cli.env)));
	await models.login(provider, "oauth", interaction);
	return { code: 0, stdout: `${JSON.stringify({ status: "ok", provider })}\n` };
}

export async function runCli(argv: string[], readStdin: () => Promise<string>, cli: CliEnv): Promise<CliResult> {
	const [verb, ...rest] = argv;
	try {
		if (verb === "agent") return await runAgent(rest, cli);
		if (verb === "login") return await runLogin(rest, cli);
		if (verb === "submit") return await runSubmit(rest, await readStdin(), cli);
		if (verb === "wake") return runWake(rest, cli);
		if (verb === "routine") return runRoutine(rest, cli);
		if (verb === "memory") return runMemory(rest, cli);
		if (verb === "children") return runChildren(rest, cli);
		if (verb === "status") return runStatus(parse(rest, { json: { type: "boolean" } }).json === true, wdHome(cli.env), cli.env);
		throw new UsageError("usage: wd agent --agent <id> --message <frame> ... | wd submit --key <key> --source <main|board> [--deliver] [--wait] | wd wake --note <text> (--at <local time> | --in <duration>) [--conversation owner|ops] | wd routine add <name> --note <text> (--every <duration> | --cron <expr>) [--conversation owner|ops] [--child] | wd routine list | wd routine remove <name> | wd children [stop <n>] | wd memory list | wd memory show <name> | wd memory forget <name> | wd login [--provider <id>] | wd status [--json]");
	} catch (error) {
		return failure(error instanceof Error ? error.message : String(error));
	}
}
