import { readFileSync } from "node:fs";
import type { BoardSettings } from "./config.ts";

export class BoardNotConfigured extends Error {
	constructor() {
		super("board is not configured");
	}
}

export class BoardError extends Error {
	readonly status: number;
	constructor(status: number, message: string) {
		super(`${status}: ${message}`);
		this.status = status;
	}
}

export type BoardMethod = "GET" | "POST" | "PATCH";

export type BoardCall = (method: BoardMethod, route: string, payload?: Record<string, unknown>) => Promise<unknown>;

export type BoardDeps = {
	readonly fetch?: typeof fetch;
	readonly readFile?: (path: string) => string;
	readonly onToken?: (token: string) => void;
};

const TASK_CHANGED = "task changed";

function resolveToken(settings: BoardSettings, readFile: (path: string) => string): string {
	if (settings.token !== undefined && settings.token.trim() !== "") return settings.token.trim();
	let text: string;
	try {
		text = readFile(settings.tokenFile);
	} catch {
		throw new BoardNotConfigured();
	}
	const token = text.trim();
	if (token === "") throw new BoardNotConfigured();
	return token;
}

function withQuery(route: string, payload: Record<string, unknown>): string {
	const query = new URLSearchParams();
	for (const [name, value] of Object.entries(payload)) {
		if (value !== undefined && value !== null && value !== "") query.set(name, String(value));
	}
	const text = query.toString();
	return text === "" ? route : `${route}?${text}`;
}

async function errorText(response: Response): Promise<string> {
	const raw = await response.text();
	try {
		const parsed = JSON.parse(raw) as { error?: unknown };
		if (typeof parsed.error === "string") return parsed.error;
	} catch {}
	return raw.trim().slice(0, 300) || response.statusText;
}

export function createBoard(settings: BoardSettings, deps: BoardDeps = {}): BoardCall {
	const send = deps.fetch ?? fetch;
	const readFile = deps.readFile ?? ((path) => readFileSync(path, "utf8"));
	const base = settings.url.replace(/\/+$/, "");
	return async (method, route, payload = {}) => {
		const token = resolveToken(settings, readFile);
		deps.onToken?.(token);
		const url = `${base}/api/v1${method === "GET" ? withQuery(route, payload) : route}`;
		const init: RequestInit = {
			method,
			headers: { authorization: `Bearer ${token}`, "content-type": "application/json" },
			...(method === "GET" ? {} : { body: JSON.stringify(payload) }),
		};
		for (let attempt = 1; ; attempt++) {
			const response = await send(url, init);
			if (response.ok) {
				const raw = await response.text();
				return raw === "" ? {} : JSON.parse(raw);
			}
			const error = (await errorText(response)).split(token).join("[redacted]");
			if (response.status === 409 && error.startsWith(TASK_CHANGED) && attempt === 1) continue;
			throw new BoardError(response.status, error);
		}
	};
}
