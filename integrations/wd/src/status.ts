import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { DEFAULT_MODEL, parseEnvFile } from "./config.ts";
import { type Cause, localTime, type Outage, readOutage } from "./outage.ts";
import { NEVER, Schedule } from "./schedule.ts";

const FAILED_SHOWN = 5;
const REASON_CHARS = 160;
const SECRET_KEYS = ["WD_TELEGRAM_TOKEN", "WD_OWNER_CHAT_ID", "OPENAI_API_KEY"] as const;

type Env = Readonly<Record<string, string | undefined>>;

export type ScheduleReport = {
	readonly wakes: number;
	readonly routines: number;
	readonly next: { readonly at: number; readonly entry: string } | null;
};

export type StatusReport = {
	readonly home: string;
	readonly process: { readonly running: boolean; readonly pid: number | null };
	readonly model: { readonly name: string; readonly from: "environment" | "env file" | "default" };
	readonly outage: { readonly cause: Cause; readonly startedAt: number; readonly resumeAt: number | null } | null;
	readonly logins: readonly { readonly provider: string; readonly type: string; readonly expiresAt: number | null }[];
	readonly spool: readonly { readonly source: string; readonly status: string; readonly count: number }[];
	readonly schedule: ScheduleReport;
	readonly failed: readonly { readonly key: string; readonly reason: string }[];
	readonly dead: readonly string[];
};

function alive(pid: number): boolean {
	try {
		process.kill(pid, 0);
		return true;
	} catch (error) {
		return (error as NodeJS.ErrnoException).code === "EPERM";
	}
}

function readText(path: string): string | undefined {
	try {
		return readFileSync(path, "utf8");
	} catch {
		return undefined;
	}
}

function lockHolder(home: string): StatusReport["process"] {
	const pid = Number.parseInt(readText(join(home, "wd.lock")) ?? "", 10);
	if (!Number.isInteger(pid) || pid <= 0) return { running: false, pid: null };
	return { running: alive(pid), pid };
}

function envFileValues(env: Env): Map<string, string> {
	const path = env.WD_ENV_FILE;
	const text = path === undefined || path === "" ? undefined : readText(path);
	return text === undefined ? new Map() : parseEnvFile(text);
}

function modelInUse(env: Env, file: Map<string, string>): StatusReport["model"] {
	if (env.WD_MODEL !== undefined && env.WD_MODEL !== "") return { name: env.WD_MODEL, from: "environment" };
	const named = file.get("WD_MODEL");
	if (named !== undefined && named !== "") return { name: named, from: "env file" };
	return { name: DEFAULT_MODEL, from: "default" };
}

function loginsIn(home: string): StatusReport["logins"] {
	const text = readText(join(home, "auth.json"));
	if (text === undefined) return [];
	try {
		const parsed = JSON.parse(text) as Record<string, { type?: unknown; expires?: unknown } | null>;
		return Object.entries(parsed).map(([provider, credential]) => ({
			provider,
			type: typeof credential?.type === "string" ? credential.type : "unknown",
			expiresAt: typeof credential?.expires === "number" ? credential.expires : null,
		}));
	} catch {
		return [];
	}
}

function scrub(text: string, secrets: readonly string[]): string {
	let out = text.replace(/\s+/g, " ").trim();
	for (const secret of secrets) out = out.split(secret).join("[redacted]");
	return out.length > REASON_CHARS ? `${out.slice(0, REASON_CHARS)}...` : out;
}

function scheduleIn(db: DatabaseSync, dbPath: string): ScheduleReport {
	const tables = db.prepare("SELECT COUNT(*) AS count FROM sqlite_master WHERE type = 'table' AND name IN ('wakes', 'routines')").get() as { count: number };
	if (Number(tables.count) < 2) return { wakes: 0, routines: 0, next: null };
	const schedule = Schedule.openReadOnly(dbPath);
	try {
		const wakes = schedule.listWakes();
		const routines = schedule.listRoutines();
		const entries = [
			...wakes.map((wake) => ({ at: wake.dueAt, entry: `wake ${wake.id}` })),
			...routines.filter((routine) => routine.nextAt < NEVER).map((routine) => ({ at: routine.nextAt, entry: `routine ${routine.name}` })),
		].sort((a, b) => a.at - b.at);
		return { wakes: wakes.length, routines: routines.length, next: entries[0] ?? null };
	} finally {
		schedule.close();
	}
}

export function buildStatus(home: string, env: Env): StatusReport {
	const dbPath = join(home, "spool.db");
	if (!existsSync(dbPath)) throw new Error(`no wd state: ${dbPath} does not exist`);
	const file = envFileValues(env);
	const secrets = SECRET_KEYS.map((name) => file.get(name)).filter((value): value is string => value !== undefined && value !== "");
	const db = new DatabaseSync(dbPath, { readOnly: true });
	try {
		db.exec("PRAGMA busy_timeout = 5000");
		const outage: Outage | undefined = readOutage({ meta: (name) => (db.prepare("SELECT value FROM meta WHERE name = ?").get(name) as { value: string } | undefined)?.value });
		const counts = db.prepare("SELECT source, status, COUNT(*) AS count FROM spool GROUP BY source, status ORDER BY source, status").all() as { source: string; status: string; count: number }[];
		const failed = db.prepare("SELECT key, result FROM spool WHERE status = 'failed' ORDER BY seq DESC LIMIT ?").all(FAILED_SHOWN) as { key: string; result: string | null }[];
		const dead = db.prepare("SELECT key FROM spool WHERE delivered = 2 ORDER BY seq").all() as { key: string }[];
		return {
			home,
			process: lockHolder(home),
			model: modelInUse(env, file),
			outage: outage === undefined || outage.closed ? null : { cause: outage.cause, startedAt: outage.startedAt, resumeAt: outage.resumeAt },
			logins: loginsIn(home),
			schedule: scheduleIn(db, dbPath),
			spool: counts.map((row) => ({ source: row.source, status: row.status, count: Number(row.count) })),
			failed: failed.map((row) => ({ key: row.key, reason: row.result === null ? "no reason recorded" : scrub(row.result, secrets) })),
			dead: dead.map((row) => row.key),
		};
	} finally {
		db.close();
	}
}

function expiry(expiresAt: number | null, now: number): string {
	if (expiresAt === null) return "no expiry recorded";
	return expiresAt > now ? `expires ${localTime(expiresAt, now)}` : `expired ${localTime(expiresAt, now)}`;
}

export function renderStatus(report: StatusReport, now: number): string {
	const lines = [`wd home: ${report.home}`];
	const { running, pid } = report.process;
	lines.push(running ? `process: running (pid ${pid})` : pid === null ? "process: not running (no lock file)" : `process: not running (stale lock, pid ${pid})`);
	lines.push(`model: ${report.model.name} (${report.model.from})`);
	const { outage } = report;
	if (outage === null) lines.push("outage: none");
	else {
		const back = outage.resumeAt === null ? "resume time unknown" : `expected back ${localTime(outage.resumeAt, now)}`;
		lines.push(`outage: ${outage.cause} since ${localTime(outage.startedAt, now)}, ${back}`);
	}
	lines.push("logins:");
	if (report.logins.length === 0) lines.push("  none");
	for (const login of report.logins) lines.push(`  ${login.provider} (${login.type}): ${expiry(login.expiresAt, now)}`);
	lines.push("spool:");
	if (report.spool.length === 0) lines.push("  empty");
	for (const row of report.spool) lines.push(`  ${row.source} ${row.status}: ${row.count}`);
	const { schedule } = report;
	lines.push(`schedule: ${schedule.wakes} ${schedule.wakes === 1 ? "wake" : "wakes"}, ${schedule.routines} ${schedule.routines === 1 ? "routine" : "routines"}`);
	lines.push(schedule.next === null ? "  next: none" : `  next: ${schedule.next.entry} at ${localTime(schedule.next.at, now)}`);
	if (report.failed.length > 0) {
		lines.push(`newest failed (up to ${FAILED_SHOWN}):`);
		for (const row of report.failed) lines.push(`  ${row.key}: ${row.reason}`);
	}
	lines.push(report.dead.length === 0 ? "outbox dead: none" : `outbox dead: ${report.dead.length}`);
	for (const key of report.dead) lines.push(`  ${key}`);
	return `${lines.join("\n")}\n`;
}

export function runStatus(json: boolean, home: string, env: Env, now: number = Date.now()): { readonly code: 0; readonly stdout: string } {
	const report = buildStatus(home, env);
	return { code: 0, stdout: json ? `${JSON.stringify(report)}\n` : renderStatus(report, now) };
}
