import { DatabaseSync } from "node:sqlite";
import { type Cron, nextAfter, nextEvery, type Parsed, parseCron } from "./cron.ts";
import { type Conversation, enableWal, type Spool } from "./spool.ts";

export type WakeState = "pending" | "fired" | "cancelled";
export type SetBy = "wd" | "owner" | "cli";

export type NewWake = {
	readonly dueAt: number;
	readonly note: string;
	readonly conversation: Conversation;
	readonly setBy: SetBy;
	readonly requestId?: string;
};

export type Wake = {
	readonly id: number;
	readonly dueAt: number;
	readonly note: string;
	readonly conversation: Conversation;
	readonly setBy: SetBy;
	readonly requestId: string | null;
	readonly state: WakeState;
	readonly createdAt: number;
	readonly firedAt: number | null;
};

export type NewRoutine = {
	readonly name: string;
	readonly everyMs?: number;
	readonly cron?: string;
	readonly note: string;
	readonly conversation: Conversation;
	readonly child?: boolean;
};

export type Routine = {
	readonly name: string;
	readonly everyMs: number | null;
	readonly cron: string | null;
	readonly note: string;
	readonly conversation: Conversation;
	readonly child: boolean;
	readonly createdAt: number;
	readonly nextAt: number;
	readonly lastFiredAt: number | null;
};

export type Due = { readonly wakes: Wake[]; readonly routines: Routine[] };

export const LATE_MS = 60_000;
export const NEVER = Number.MAX_SAFE_INTEGER;
export const LOOK_NAME = "look";
export const LOOK_CRON = "0 8-20/3 * * *";
export const LOOK_NOTE =
	"Look around for work that needs the owner. Check open handoffs and waggledance runs with the projects, state and runs tools, and the board with the board tools, for work that is stuck, late, failed or waiting on the owner. Report only what needs the owner, in short Vietnamese, naming where each finding is (project, run or task key). If nothing does, answer exactly [im lặng].";

export const TIDY_NAME = "memory-tidy";
export const TIDY_THRESHOLD = 5;
export const TIDY_CRON = "0 3 * * *";
export const TIDY_NOTE =
	"Tidy your memory: forget expired memories, forget one of two memories that say the same thing, correct the wrong one of two that contradict, shorten descriptions over one line; add no new facts and keep owner rules in the owner's words. Answer with one line saying what you changed.";

const LOOK_SEEDED = "look_seeded";
const TIDY_SEEDED = "memory_tidy_seeded";
const NAME = /^[A-Za-z0-9_-]{1,64}$/;

const SCHEMA = `
CREATE TABLE IF NOT EXISTS wakes (
	id INTEGER PRIMARY KEY AUTOINCREMENT,
	due_at INTEGER NOT NULL,
	note TEXT NOT NULL,
	conversation TEXT NOT NULL,
	set_by TEXT NOT NULL,
	request_id TEXT UNIQUE,
	state TEXT NOT NULL DEFAULT 'pending',
	created_at INTEGER NOT NULL,
	fired_at INTEGER
);
CREATE TABLE IF NOT EXISTS routines (
	name TEXT PRIMARY KEY,
	every_ms INTEGER,
	cron TEXT,
	note TEXT NOT NULL,
	conversation TEXT NOT NULL,
	created_at INTEGER NOT NULL,
	next_at INTEGER NOT NULL,
	last_fired_at INTEGER,
	child INTEGER NOT NULL DEFAULT 0
);
`;

type RawWake = {
	id: number;
	due_at: number;
	note: string;
	conversation: string;
	set_by: string;
	request_id: string | null;
	state: string;
	created_at: number;
	fired_at: number | null;
};

type RawRoutine = {
	name: string;
	every_ms: number | null;
	cron: string | null;
	note: string;
	conversation: string;
	child?: number;
	created_at: number;
	next_at: number;
	last_fired_at: number | null;
};

const conversationOf = (value: string): Conversation => (value === "ops" ? "ops" : "owner");

function toWake(raw: RawWake): Wake {
	return {
		id: raw.id,
		dueAt: raw.due_at,
		note: raw.note,
		conversation: conversationOf(raw.conversation),
		setBy: raw.set_by as SetBy,
		requestId: raw.request_id,
		state: raw.state as WakeState,
		createdAt: raw.created_at,
		firedAt: raw.fired_at,
	};
}

function toRoutine(raw: RawRoutine): Routine {
	return {
		name: raw.name,
		everyMs: raw.every_ms,
		cron: raw.cron,
		note: raw.note,
		conversation: conversationOf(raw.conversation),
		child: raw.child === 1,
		createdAt: raw.created_at,
		nextAt: raw.next_at,
		lastFiredAt: raw.last_fired_at,
	};
}

function cronOf(routine: Pick<Routine, "cron">): Cron | undefined {
	const parsed = routine.cron === null ? undefined : parseCron(routine.cron);
	return parsed?.ok ? parsed.value : undefined;
}

export function nextTime(routine: Pick<Routine, "everyMs" | "cron" | "createdAt">, after: number): number {
	if (routine.everyMs !== null) return nextEvery(routine.createdAt, routine.everyMs, after);
	const cron = cronOf(routine);
	return (cron === undefined ? undefined : nextAfter(cron, after)) ?? NEVER;
}

export class Schedule {
	readonly #db: DatabaseSync;

	private constructor(db: DatabaseSync) {
		this.#db = db;
	}

	static open(path: string): Schedule {
		const db = new DatabaseSync(path);
		db.exec("PRAGMA busy_timeout = 5000");
		enableWal(db);
		db.exec("PRAGMA synchronous = NORMAL");
		db.exec(SCHEMA);
		const columns = db.prepare("PRAGMA table_info(routines)").all() as { name: string }[];
		if (!columns.some((column) => column.name === "child")) db.exec("ALTER TABLE routines ADD COLUMN child INTEGER NOT NULL DEFAULT 0");
		return new Schedule(db);
	}

	static openReadOnly(path: string): Schedule {
		const db = new DatabaseSync(path, { readOnly: true });
		db.exec("PRAGMA busy_timeout = 5000");
		return new Schedule(db);
	}

	addWake(wake: NewWake, now: number = Date.now()): Wake {
		const inserted = this.#db
			.prepare(
				"INSERT OR IGNORE INTO wakes (due_at, note, conversation, set_by, request_id, created_at) VALUES (?, ?, ?, ?, ?, ?)",
			)
			.run(wake.dueAt, wake.note, wake.conversation, wake.setBy, wake.requestId ?? null, now);
		const raw =
			Number(inserted.changes) > 0
				? (this.#db.prepare("SELECT * FROM wakes WHERE id = ?").get(Number(inserted.lastInsertRowid)) as RawWake)
				: (this.#db.prepare("SELECT * FROM wakes WHERE request_id = ?").get(wake.requestId ?? null) as RawWake);
		return toWake(raw);
	}

	cancelWake(id: number): boolean {
		const result = this.#db.prepare("UPDATE wakes SET state = 'cancelled' WHERE id = ? AND state = 'pending'").run(id);
		return Number(result.changes) > 0;
	}

	listWakes(state: WakeState = "pending"): Wake[] {
		const rows = this.#db.prepare("SELECT * FROM wakes WHERE state = ? ORDER BY due_at, id").all(state) as RawWake[];
		return rows.map(toWake);
	}

	setRoutine(input: NewRoutine, now: number = Date.now()): Parsed<Routine> {
		if (!NAME.test(input.name)) {
			return { ok: false, error: `bad routine name ${JSON.stringify(input.name)}: use letters, digits, "-" and "_", at most 64 characters` };
		}
		if ((input.everyMs === undefined) === (input.cron === undefined)) {
			return { ok: false, error: "give exactly one of every and cron" };
		}
		if (input.everyMs !== undefined && !(Number.isSafeInteger(input.everyMs) && input.everyMs > 0)) {
			return { ok: false, error: "every must be more than 0" };
		}
		if (input.cron !== undefined) {
			const parsed = parseCron(input.cron);
			if (!parsed.ok) return { ok: false, error: `bad cron expression ${JSON.stringify(input.cron)}: ${parsed.error}` };
		}
		const entry = { everyMs: input.everyMs ?? null, cron: input.cron?.trim() ?? null, createdAt: now };
		const nextAt = nextTime(entry, now);
		if (nextAt === NEVER) return { ok: false, error: `bad cron expression ${JSON.stringify(input.cron)}: its time never comes` };
		this.#db
			.prepare(
				`INSERT INTO routines (name, every_ms, cron, note, conversation, child, created_at, next_at, last_fired_at)
				VALUES (?, ?, ?, ?, ?, ?, ?, ?, NULL)
				ON CONFLICT(name) DO UPDATE SET every_ms = excluded.every_ms, cron = excluded.cron, note = excluded.note,
				conversation = excluded.conversation, child = excluded.child, created_at = excluded.created_at, next_at = excluded.next_at, last_fired_at = NULL`,
			)
			.run(input.name, entry.everyMs, entry.cron, input.note, input.conversation, input.child === true ? 1 : 0, now, nextAt);
		return { ok: true, value: toRoutine(this.#db.prepare("SELECT * FROM routines WHERE name = ?").get(input.name) as RawRoutine) };
	}

	removeRoutine(name: string): boolean {
		return Number(this.#db.prepare("DELETE FROM routines WHERE name = ?").run(name).changes) > 0;
	}

	listRoutines(): Routine[] {
		const rows = this.#db.prepare("SELECT * FROM routines ORDER BY name").all() as RawRoutine[];
		return rows.map(toRoutine);
	}

	nextDue(): number | undefined {
		const row = this.#db
			.prepare(
				`SELECT MIN(at) AS at FROM (
					SELECT due_at AS at FROM wakes WHERE state = 'pending'
					UNION ALL SELECT next_at AS at FROM routines WHERE next_at < ?
				)`,
			)
			.get(NEVER) as { at: number | null };
		return row.at ?? undefined;
	}

	due(now: number): Due {
		const wakes = this.#db
			.prepare("SELECT * FROM wakes WHERE state = 'pending' AND due_at <= ? ORDER BY due_at, id")
			.all(now) as RawWake[];
		const routines = this.#db.prepare("SELECT * FROM routines WHERE next_at <= ? ORDER BY next_at, name").all(now) as RawRoutine[];
		return { wakes: wakes.map(toWake), routines: routines.map(toRoutine) };
	}

	markFired(id: number, now: number = Date.now()): void {
		this.#db.prepare("UPDATE wakes SET state = 'fired', fired_at = ? WHERE id = ? AND state = 'pending'").run(now, id);
	}

	advance(name: string, now: number, fired = false): void {
		const raw = this.#db.prepare("SELECT * FROM routines WHERE name = ?").get(name) as RawRoutine | undefined;
		if (raw === undefined) return;
		const routine = toRoutine(raw);
		this.#db
			.prepare("UPDATE routines SET next_at = ?, last_fired_at = ? WHERE name = ?")
			.run(nextTime(routine, now), fired ? now : routine.lastFiredAt, name);
	}

	settle(now: number): void {
		for (const routine of this.listRoutines()) {
			const late = now - routine.nextAt > LATE_MS;
			const recount = routine.cron !== null && routine.nextAt > now;
			if (late || recount) this.advance(routine.name, now);
		}
	}

	seedLook(now: number, spool: Pick<Spool, "meta" | "setMeta">): void {
		if (spool.meta(LOOK_SEEDED) !== undefined) return;
		this.setRoutine({ name: LOOK_NAME, cron: LOOK_CRON, note: LOOK_NOTE, conversation: "owner", child: true }, now);
		spool.setMeta(LOOK_SEEDED, String(now));
	}

	seedTidy(now: number, spool: Pick<Spool, "meta" | "setMeta">): void {
		if (spool.meta(TIDY_SEEDED) !== undefined) return;
		this.setRoutine({ name: TIDY_NAME, cron: TIDY_CRON, note: TIDY_NOTE, conversation: "ops" }, now);
		spool.setMeta(TIDY_SEEDED, String(now));
	}

	close(): void {
		this.#db.close();
	}
}
