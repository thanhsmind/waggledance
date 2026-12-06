import { DatabaseSync } from "node:sqlite";

export type Conversation = "owner" | "ops";
export type Lane = Conversation | `child-${number}`;
export type SpoolStatus = "pending" | "running" | "done" | "failed";
export type Delivered = 0 | 1 | 2;

export type NewSpoolRow = {
	readonly key: string;
	readonly source: string;
	readonly text: string;
	readonly deliver: boolean;
	readonly conversation: Lane;
};

export type SpoolRow = NewSpoolRow & {
	readonly seq: number;
	readonly attempt: number;
	readonly status: SpoolStatus;
	readonly result: string | null;
	readonly submissionId: string | null;
	readonly delivered: Delivered;
};

type Raw = {
	seq: number;
	key: string;
	source: string;
	text: string;
	deliver: number;
	conversation: string;
	attempt: number;
	status: string;
	result: string | null;
	submission_id: string | null;
	delivered: number;
};

export const SPOOL_SCHEMA = `
CREATE TABLE IF NOT EXISTS spool (
	seq INTEGER PRIMARY KEY AUTOINCREMENT,
	key TEXT NOT NULL UNIQUE,
	source TEXT NOT NULL,
	text TEXT NOT NULL,
	deliver INTEGER NOT NULL,
	conversation TEXT NOT NULL,
	attempt INTEGER NOT NULL DEFAULT 1,
	status TEXT NOT NULL DEFAULT 'pending',
	result TEXT,
	submission_id TEXT,
	delivered INTEGER NOT NULL DEFAULT 0,
	created_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS outbox (
	submission_id TEXT NOT NULL,
	part_index INTEGER NOT NULL,
	sent_at INTEGER NOT NULL,
	PRIMARY KEY (submission_id, part_index)
);
CREATE TABLE IF NOT EXISTS meta (
	name TEXT PRIMARY KEY,
	value TEXT NOT NULL
);
`;

const CHILD_LANE = /^child-\d+$/;

function laneOf(value: string): Lane {
	if (value === "ops") return "ops";
	return CHILD_LANE.test(value) ? (value as Lane) : "owner";
}

function toRow(raw: Raw): SpoolRow {
	return {
		seq: raw.seq,
		key: raw.key,
		source: raw.source,
		text: raw.text,
		deliver: raw.deliver === 1,
		conversation: laneOf(raw.conversation),
		attempt: raw.attempt,
		status: raw.status as SpoolStatus,
		result: raw.result,
		submissionId: raw.submission_id,
		delivered: raw.delivered as Delivered,
	};
}

const WAL_ATTEMPTS = 50;

export function enableWal(db: DatabaseSync): void {
	for (let attempt = 1; ; attempt++) {
		try {
			db.exec("PRAGMA journal_mode = WAL");
			return;
		} catch (error) {
			const locked = error instanceof Error && /locked|busy/i.test(error.message);
			if (!locked || attempt >= WAL_ATTEMPTS) throw error;
			Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 20 + attempt * 5);
		}
	}
}

export function insertSpoolRow(db: DatabaseSync, row: NewSpoolRow, now: number): boolean {
	const result = db
		.prepare("INSERT OR IGNORE INTO spool (key, source, text, deliver, conversation, created_at) VALUES (?, ?, ?, ?, ?, ?)")
		.run(row.key, row.source, row.text, row.deliver ? 1 : 0, row.conversation, now);
	return Number(result.changes) > 0;
}

export class Spool {
	readonly #db: DatabaseSync;

	private constructor(db: DatabaseSync) {
		this.#db = db;
	}

	static open(path: string): Spool {
		const db = new DatabaseSync(path);
		db.exec("PRAGMA busy_timeout = 5000");
		enableWal(db);
		db.exec("PRAGMA synchronous = NORMAL");
		db.exec(SPOOL_SCHEMA);
		return new Spool(db);
	}

	insert(row: NewSpoolRow): boolean {
		return insertSpoolRow(this.#db, row, Date.now());
	}

	get(key: string): SpoolRow | undefined {
		const raw = this.#db.prepare("SELECT * FROM spool WHERE key = ?").get(key) as Raw | undefined;
		return raw === undefined ? undefined : toRow(raw);
	}

	retryFailed(key: string): boolean {
		const result = this.#db
			.prepare(
				"UPDATE spool SET status = 'pending', attempt = attempt + 1, result = NULL, submission_id = NULL WHERE key = ? AND status = 'failed'",
			)
			.run(key);
		return Number(result.changes) > 0;
	}

	hold(seq: number): void {
		this.#db
			.prepare("UPDATE spool SET status = 'pending', attempt = attempt + 1, result = NULL, submission_id = NULL WHERE seq = ?")
			.run(seq);
	}

	runnable(): SpoolRow[] {
		const rows = this.#db
			.prepare("SELECT * FROM spool WHERE status IN ('pending', 'running') ORDER BY seq")
			.all() as Raw[];
		return rows.map(toRow);
	}

	markRunning(seq: number, submissionId: string): void {
		this.#db.prepare("UPDATE spool SET status = 'running', submission_id = ? WHERE seq = ?").run(submissionId, seq);
	}

	finish(seq: number, status: "done" | "failed", result: string): void {
		this.#db.prepare("UPDATE spool SET status = ?, result = ? WHERE seq = ?").run(status, result, seq);
	}

	abandon(key: string): boolean {
		const result = this.#db
			.prepare(
				"INSERT OR IGNORE INTO meta (name, value) SELECT ?, ? WHERE EXISTS (SELECT 1 FROM spool WHERE key = ? AND status IN ('pending', 'running'))",
			)
			.run(`abandoned:${key}`, String(Date.now()), key);
		return Number(result.changes) > 0;
	}

	latePending(maxTries: number): SpoolRow[] {
		const rows = this.#db
			.prepare(
				`SELECT s.* FROM spool s
				JOIN meta a ON a.name = 'abandoned:' || s.key
				WHERE s.status = 'done' AND s.source = 'board'
				AND NOT EXISTS (SELECT 1 FROM meta p WHERE p.name = 'late-posted:' || s.key)
				AND COALESCE((SELECT CAST(value AS INTEGER) FROM meta t WHERE t.name = 'late-tries:' || s.key), 0) < ?
				ORDER BY s.seq`,
			)
			.all(maxTries) as Raw[];
		return rows.map(toRow);
	}

	markLatePosted(key: string): void {
		this.setMeta(`late-posted:${key}`, String(Date.now()));
	}

	countLateTry(key: string): void {
		const name = `late-tries:${key}`;
		this.setMeta(name, String(Number(this.meta(name) ?? "0") + 1));
	}

	undelivered(): SpoolRow[] {
		const rows = this.#db
			.prepare("SELECT * FROM spool WHERE status = 'done' AND deliver = 1 AND delivered = 0 ORDER BY seq")
			.all() as Raw[];
		return rows.map(toRow);
	}

	setDelivered(seq: number, delivered: 1 | 2): void {
		this.#db.prepare("UPDATE spool SET delivered = ? WHERE seq = ?").run(delivered, seq);
	}

	hasPart(submissionId: string, partIndex: number): boolean {
		return (
			this.#db
				.prepare("SELECT 1 FROM outbox WHERE submission_id = ? AND part_index = ?")
				.get(submissionId, partIndex) !== undefined
		);
	}

	markSending(submissionId: string, partIndex: number): boolean {
		const name = `sending:${submissionId}:${partIndex}`;
		const seen = this.meta(name) !== undefined;
		this.setMeta(name, String(Date.now()));
		return seen;
	}

	recordPart(submissionId: string, partIndex: number): void {
		this.#db.prepare("DELETE FROM meta WHERE name = ?").run(`sending:${submissionId}:${partIndex}`);
		this.#db
			.prepare("INSERT OR IGNORE INTO outbox (submission_id, part_index, sent_at) VALUES (?, ?, ?)")
			.run(submissionId, partIndex, Date.now());
	}

	meta(name: string): string | undefined {
		const row = this.#db.prepare("SELECT value FROM meta WHERE name = ?").get(name) as { value: string } | undefined;
		return row?.value;
	}

	setMeta(name: string, value: string): void {
		this.#db
			.prepare("INSERT INTO meta (name, value) VALUES (?, ?) ON CONFLICT(name) DO UPDATE SET value = excluded.value")
			.run(name, value);
	}

	bumpMeta(name: string): void {
		this.#db
			.prepare("INSERT INTO meta (name, value) VALUES (?, '1') ON CONFLICT(name) DO UPDATE SET value = CAST(value AS INTEGER) + 1")
			.run(name);
	}

	deleteMeta(name: string): void {
		this.#db.prepare("DELETE FROM meta WHERE name = ?").run(name);
	}

	offset(): number | undefined {
		const value = this.meta("telegram_offset");
		return value === undefined ? undefined : Number(value);
	}

	advanceOffset(next: number): void {
		const current = this.offset();
		if (current === undefined || next > current) this.setMeta("telegram_offset", String(next));
	}

	close(): void {
		this.#db.close();
	}
}
