import { mkdirSync, readdirSync, readFileSync, renameSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import type { Spool } from "./spool.ts";

export const NAME = /^[a-z0-9][a-z0-9-]{0,63}$/;
export const MAX_DESCRIPTION = 200;
export const MAX_BODY = 8192;
export const INDEX_LINES = 200;
export const INDEX_CHARS = 25_000;
export const CHANGES_KEY = "memory_changes";

const SOURCE = /^(owner|wd|board|leader:[a-z0-9][a-z0-9-]{0,63})$/;
const DAY = /^\d{4}-\d{2}-\d{2}$/;
const TOKEN_PREFIX = /(^|[^A-Za-z0-9])(sk-|ghp_|gho_|github_pat_|xox|AKIA|glpat-|Bearer |-----BEGIN)/;
const RUN = /[A-Za-z0-9_+/=-]{32,}/g;
const URL_ANYWHERE = /[a-z][a-z0-9+.-]*:\/\/\S*/i;
const LINK_TOKEN = /^[a-z0-9-]+(\.[a-z0-9-]+)+\//;
const PATH_TOKEN = /^(\/|~\/|\.\/)/;
const DAY_MS = 86_400_000;

export type MemoryInput = {
	readonly name: string;
	readonly description: string;
	readonly body: string;
	readonly source: string;
	readonly expires?: string | undefined;
};

export type StoredMemory = {
	readonly name: string;
	readonly description: string;
	readonly source: string;
	readonly created: string;
	readonly updated: string;
	readonly expires?: string;
	readonly body: string;
};

export type MemoryList = { readonly memories: StoredMemory[]; readonly problems: string[] };

export class MemoryRefused extends Error {}

function mixedRun(text: string): boolean {
	for (const run of text.match(RUN) ?? []) {
		if (/[A-Z]/.test(run) && /[a-z]/.test(run) && /\d/.test(run)) return true;
	}
	return false;
}

function afterPath(token: string, from: number): string {
	const cut = token.slice(from).search(/[?#]/);
	return cut < 0 ? "" : token.slice(from + cut);
}

function tokenSecret(raw: string): boolean {
	const token = raw.replace(/^[([<"']+/, "").replace(/[)\]>"',.;:]+$/, "");
	const found = URL_ANYWHERE.exec(token);
	if (found) {
		if (mixedRun(token.slice(0, found.index))) return true;
		const link = found[0].replace(/[)\]>"',.;:]+$/, "");
		try {
			const url = new URL(link);
			return [url.username, url.password, url.search, url.hash].some(mixedRun);
		} catch {
			return mixedRun(link);
		}
	}
	if (LINK_TOKEN.test(token) || PATH_TOKEN.test(token)) return mixedRun(afterPath(token, 0));
	return mixedRun(token);
}

function looksSecret(text: string): boolean {
	return TOKEN_PREFIX.test(text) || text.split(/\s+/).some(tokenSecret);
}

function localDay(ms: number): string {
	const date = new Date(ms);
	const pad = (value: number) => String(value).padStart(2, "0");
	return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}`;
}

function dayNumber(ms: number): number {
	const date = new Date(ms);
	return Date.UTC(date.getFullYear(), date.getMonth(), date.getDate()) / DAY_MS;
}

function size(chars: number): string {
	if (chars < 1000) return `${chars} bytes`;
	return `${(chars / 1000).toFixed(1).replace(/\.0$/, "")}KB`;
}

function render(memory: StoredMemory): string {
	const lines = [
		"---",
		`name: ${memory.name}`,
		`description: ${memory.description}`,
		`source: ${memory.source}`,
		`created: ${memory.created}`,
		`updated: ${memory.updated}`,
		...(memory.expires === undefined ? [] : [`expires: ${memory.expires}`]),
		"---",
	];
	return `${lines.join("\n")}\n${memory.body}\n`;
}

function parse(name: string, text: string): StoredMemory | undefined {
	const lines = text.split("\n");
	if (lines[0] !== "---") return undefined;
	const end = lines.indexOf("---", 1);
	if (end < 0) return undefined;
	const fields = new Map<string, string>();
	for (const line of lines.slice(1, end)) {
		const colon = line.indexOf(": ");
		if (colon > 0) fields.set(line.slice(0, colon), line.slice(colon + 2));
	}
	const description = fields.get("description");
	const source = fields.get("source");
	const created = fields.get("created");
	const updated = fields.get("updated");
	if (fields.get("name") !== name || description === undefined || source === undefined || created === undefined || updated === undefined) {
		return undefined;
	}
	if (!SOURCE.test(source) || Number.isNaN(Date.parse(updated))) return undefined;
	const expires = fields.get("expires");
	if (expires !== undefined && !DAY.test(expires)) return undefined;
	const body = lines.slice(end + 1).join("\n").replace(/\n$/, "");
	return { name, description, source, created, updated, ...(expires === undefined ? {} : { expires }), body };
}

export class Memory {
	readonly #dir: string;
	readonly #spool: Spool | undefined;

	constructor(home: string, spool?: Spool) {
		this.#dir = join(home, "memory");
		this.#spool = spool;
		mkdirSync(this.#dir, { recursive: true, mode: 0o700 });
	}

	#path(name: string): string {
		if (!NAME.test(name)) throw new MemoryRefused(`bad name ${JSON.stringify(name)}: use lowercase letters, digits and -, at most 64 characters, starting with a letter or digit`);
		return join(this.#dir, `${name}.md`);
	}

	save(input: MemoryInput, now: number, countChange = true): StoredMemory {
		const path = this.#path(input.name);
		const description = input.description.trim();
		if (description === "" || description.includes("\n") || description.length > MAX_DESCRIPTION) {
			throw new MemoryRefused(`the description must be one line of 1 to ${MAX_DESCRIPTION} characters`);
		}
		if (Buffer.byteLength(input.body) > MAX_BODY) throw new MemoryRefused(`the body is over ${MAX_BODY} bytes: shorten it or split it into two memories`);
		if (!SOURCE.test(input.source)) throw new MemoryRefused("source must be owner, wd, board or leader:<project id>");
		const expires = input.expires?.trim() === "" ? undefined : input.expires?.trim();
		if (expires !== undefined && !DAY.test(expires)) throw new MemoryRefused("expires must be a date like 2026-12-31");
		if (/[\[\]]/.test(description)) throw new MemoryRefused("the description cannot contain [ or ]: remove the brackets");
		if (looksSecret(description) || looksSecret(input.body)) {
			throw new MemoryRefused("the text looks like a secret, token or key, so nothing was saved. Tell the owner it was refused for that reason and save the memory without the secret");
		}
		const previous = this.read(input.name);
		const stored: StoredMemory = {
			name: input.name,
			description,
			source: input.source,
			created: previous?.created ?? new Date(now).toISOString(),
			updated: new Date(now).toISOString(),
			...(expires === undefined ? {} : { expires }),
			body: input.body.replace(/\n+$/, ""),
		};
		const temp = join(this.#dir, `.${input.name}.${process.pid}.tmp`);
		writeFileSync(temp, render(stored), { mode: 0o600 });
		renameSync(temp, path);
		if (countChange) this.#counter().bumpMeta(CHANGES_KEY);
		return stored;
	}

	forget(name: string, countChange = true): boolean {
		const path = this.#path(name);
		const existed = this.read(name) !== undefined || this.#exists(path);
		rmSync(path, { force: true });
		if (existed && countChange) this.#counter().bumpMeta(CHANGES_KEY);
		return existed;
	}

	#counter(): Spool {
		if (this.#spool === undefined) throw new Error("memory was opened without a spool, so changes cannot be counted");
		return this.#spool;
	}

	#exists(path: string): boolean {
		try {
			readFileSync(path);
			return true;
		} catch {
			return false;
		}
	}

	read(name: string): StoredMemory | undefined {
		const path = this.#path(name);
		try {
			return parse(name, readFileSync(path, "utf8"));
		} catch {
			return undefined;
		}
	}

	list(): MemoryList {
		const memories: StoredMemory[] = [];
		const problems: string[] = [];
		for (const file of readdirSync(this.#dir).sort()) {
			if (!file.endsWith(".md")) continue;
			const name = file.slice(0, -3);
			const memory = NAME.test(name) ? this.read(name) : undefined;
			if (memory === undefined) problems.push(name);
			else memories.push(memory);
		}
		memories.sort((a, b) => Date.parse(b.updated) - Date.parse(a.updated) || a.name.localeCompare(b.name));
		return { memories, problems };
	}

	changes(): number {
		return Number(this.#counter().meta(CHANGES_KEY) ?? "0");
	}

	resetChanges(): void {
		this.#counter().setMeta(CHANGES_KEY, "0");
	}

	renderIndex(now: number): string {
		const { memories } = this.list();
		const today = localDay(now);
		const live = memories.filter((memory) => memory.expires === undefined || memory.expires >= today);
		const expired = memories.length - live.length;
		if (memories.length === 0) return `memory: empty; ${this.changes()} changes since the last tidy`;
		const chars = memories.reduce((total, memory) => total + Buffer.byteLength(render(memory)), 0);
		const status = `memory: ${memories.length} memories, ${size(chars)}; ${expired} expired; ${this.changes()} changes since the last tidy`;
		const lines = live.map((memory) => {
			const age = dayNumber(now) - dayNumber(Date.parse(memory.updated));
			return `- ${memory.name}: ${memory.description} [${memory.source}]${age >= 2 ? ` (${age} days old)` : ""}`;
		});
		let kept = lines.slice(0, INDEX_LINES);
		let total = status.length;
		let fit = 0;
		for (const line of kept) {
			if (total + 1 + line.length > INDEX_CHARS) break;
			total += 1 + line.length;
			fit += 1;
		}
		kept = kept.slice(0, fit);
		const out = [status, ...kept];
		if (kept.length < lines.length) out.push(`(${lines.length - kept.length} more memories left out of this index; use memory_list)`);
		return out.join("\n");
	}
}
