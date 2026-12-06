import { DatabaseSync } from "node:sqlite";
import type { Parsed } from "./cron.ts";
import { type Conversation, enableWal, insertSpoolRow, type Lane, SPOOL_SCHEMA } from "./spool.ts";

export const MAX_WORKING = 5;

export type ChildStatus = "working" | "done" | "failed" | "stopped";

export type NewChild = {
	readonly startKey: string;
	readonly parent: Conversation;
	readonly brief: string;
	readonly routine?: string;
};

export type Child = {
	readonly id: number;
	readonly startKey: string;
	readonly parent: Conversation;
	readonly brief: string;
	readonly conversationId: number | null;
	readonly status: ChildStatus;
	readonly startedAt: number;
	readonly endedAt: number | null;
	readonly answer: string | null;
	readonly stopRequested: boolean;
	readonly routine: string | null;
};

type Raw = {
	id: number;
	start_key: string;
	parent: string;
	brief: string;
	conversation_id: number | null;
	status: string;
	started_at: number;
	ended_at: number | null;
	answer: string | null;
	stop_requested: number;
	routine: string | null;
};

const SCHEMA = `
CREATE TABLE IF NOT EXISTS children (
	id INTEGER PRIMARY KEY AUTOINCREMENT,
	start_key TEXT NOT NULL UNIQUE,
	parent TEXT NOT NULL,
	brief TEXT NOT NULL,
	conversation_id INTEGER,
	status TEXT NOT NULL DEFAULT 'working',
	started_at INTEGER NOT NULL,
	ended_at INTEGER,
	answer TEXT,
	stop_requested INTEGER NOT NULL DEFAULT 0,
	routine TEXT
);
`;

const CHILD_LANE = /^child-(\d+)$/;

export function childLane(id: number): Lane {
	return `child-${id}`;
}

export function childIdOf(lane: Lane): number | undefined {
	const match = CHILD_LANE.exec(lane);
	return match === null ? undefined : Number(match[1]);
}

function toChild(raw: Raw): Child {
	return {
		id: raw.id,
		startKey: raw.start_key,
		parent: raw.parent === "ops" ? "ops" : "owner",
		brief: raw.brief,
		conversationId: raw.conversation_id,
		status: raw.status as ChildStatus,
		startedAt: raw.started_at,
		endedAt: raw.ended_at,
		answer: raw.answer,
		stopRequested: raw.stop_requested === 1,
		routine: raw.routine,
	};
}

export class Children {
	readonly #db: DatabaseSync;

	private constructor(db: DatabaseSync) {
		this.#db = db;
	}

	static open(path: string): Children {
		const db = new DatabaseSync(path);
		db.exec("PRAGMA busy_timeout = 5000");
		enableWal(db);
		db.exec("PRAGMA synchronous = NORMAL");
		db.exec(SPOOL_SCHEMA);
		db.exec(SCHEMA);
		return new Children(db);
	}

	#transaction<T>(run: () => T): T {
		this.#db.exec("BEGIN IMMEDIATE");
		try {
			const value = run();
			this.#db.exec("COMMIT");
			return value;
		} catch (error) {
			this.#db.exec("ROLLBACK");
			throw error;
		}
	}

	startChild(input: NewChild, now: number): Parsed<Child> {
		return this.#transaction(() => {
			const known = this.#db.prepare("SELECT * FROM children WHERE start_key = ?").get(input.startKey) as Raw | undefined;
			if (known !== undefined) return { ok: true, value: toChild(known) };
			if (this.working().length >= MAX_WORKING) {
				return { ok: false, error: `${MAX_WORKING} children are already working, the most allowed at once. Wait for one to finish or stop one.` };
			}
			const inserted = this.#db
				.prepare("INSERT INTO children (start_key, parent, brief, started_at, routine) VALUES (?, ?, ?, ?, ?)")
				.run(input.startKey, input.parent, input.brief, now, input.routine ?? null);
			const id = Number(inserted.lastInsertRowid);
			insertSpoolRow(
				this.#db,
				{
					key: `child-${id}-brief`,
					source: "session",
					text: `[con ${id} của wd, từ ${input.parent}]\n${input.brief}`,
					deliver: false,
					conversation: childLane(id),
				},
				now,
			);
			return { ok: true, value: toChild(this.#db.prepare("SELECT * FROM children WHERE id = ?").get(id) as Raw) };
		});
	}

	addMessage(id: number, key: string, text: string, now: number): Parsed<Child> {
		return this.#transaction(() => {
			const child = this.get(id);
			if (child === undefined) return { ok: false, error: `no child ${id}.` };
			if (child.status !== "working") return { ok: false, error: `child ${id} is ${child.status}, not working: it takes no message.` };
			insertSpoolRow(this.#db, { key, source: "session", text, deliver: false, conversation: childLane(id) }, now);
			return { ok: true, value: child };
		});
	}

	get(id: number): Child | undefined {
		const raw = this.#db.prepare("SELECT * FROM children WHERE id = ?").get(id) as Raw | undefined;
		return raw === undefined ? undefined : toChild(raw);
	}

	list(): Child[] {
		return (this.#db.prepare("SELECT * FROM children ORDER BY id").all() as Raw[]).map(toChild);
	}

	working(): Child[] {
		return (this.#db.prepare("SELECT * FROM children WHERE status = 'working' ORDER BY id").all() as Raw[]).map(toChild);
	}

	setConversation(id: number, conversationId: number): void {
		this.#db.prepare("UPDATE children SET conversation_id = ? WHERE id = ?").run(conversationId, id);
	}

	setAnswer(id: number, answer: string): void {
		this.#db.prepare("UPDATE children SET answer = ? WHERE id = ?").run(answer, id);
	}

	finish(id: number, status: "done" | "failed", answer: string, now: number): void {
		this.#db
			.prepare("UPDATE children SET status = ?, answer = ?, ended_at = ? WHERE id = ? AND status = 'working'")
			.run(status, answer, now, id);
	}

	requestStop(id: number): boolean {
		const result = this.#db.prepare("UPDATE children SET stop_requested = 1 WHERE id = ? AND status = 'working'").run(id);
		return Number(result.changes) > 0;
	}

	stopRequested(): Child[] {
		return (
			this.#db.prepare("SELECT * FROM children WHERE status = 'working' AND stop_requested = 1 ORDER BY id").all() as Raw[]
		).map(toChild);
	}

	markStopped(id: number, now: number): void {
		this.#db.prepare("UPDATE children SET status = 'stopped', ended_at = ? WHERE id = ? AND status = 'working'").run(now, id);
	}

	close(): void {
		this.#db.close();
	}
}
