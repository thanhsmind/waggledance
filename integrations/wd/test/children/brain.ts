import type { AssistantMessage, Message, TranscriptContext } from "@earendil-works/pi-ai";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { fauxAssistantMessage, type FauxResponseStep } from "@earendil-works/pi-ai/providers/faux";

export type Request = {
	readonly first: string;
	readonly last: Message | undefined;
	readonly tools: readonly string[];
	readonly signal: AbortSignal | undefined;
};

export type Reply = AssistantMessage | string | Promise<AssistantMessage | string>;

function text(message: Message | undefined): string {
	if (message === undefined || message.role === "system") return "";
	if (typeof message.content === "string") return message.content;
	return message.content.flatMap((block) => (block.type === "text" ? [block.text] : [])).join("");
}

function toolsOf(transcript: TranscriptContext): string[] {
	const tools = new Set<string>();
	for (const entry of transcript.messages) {
		if (entry.role !== "system") continue;
		for (const tool of entry.toolsAdded ?? []) tools.add(tool.name);
		for (const tool of entry.toolsRemoved ?? []) tools.delete(tool.name);
	}
	return [...tools].sort();
}

export function brain(answer: (request: Request) => Reply, steps = 400) {
	const requests: Request[] = [];
	const step: FauxResponseStep = async (transcript, options) => {
		const spoken = transcript.messages.filter((entry) => entry.role !== "system");
		const request: Request = {
			first: text(spoken.find((entry) => entry.role === "user")),
			last: spoken.at(-1),
			tools: toolsOf(transcript),
			signal: options?.signal,
		};
		requests.push(request);
		const reply = await answer(request);
		return typeof reply === "string" ? fauxAssistantMessage(reply) : reply;
	};
	return { requests, steps: Array.from({ length: steps }, () => step) };
}

export function lastText(request: Request): string {
	return text(request.last);
}

export function toolResult(request: Request): { readonly isError: boolean; readonly text: string } | undefined {
	const last = request.last;
	if (last === undefined || last.role !== "toolResult") return undefined;
	return { isError: last.isError, text: text(last) };
}

export const isChild = (request: Request, id?: number) => request.first.startsWith(id === undefined ? "[con " : `[con ${id} của wd`);

export function held(signal: AbortSignal | undefined, release: Promise<void>): Promise<string> {
	return new Promise((resolve, reject) => {
		if (signal?.aborted) return reject(signal.reason);
		signal?.addEventListener("abort", () => reject(signal.reason), { once: true });
		void release.then(() => resolve("released"));
	});
}

export const D1_TOOLS = [
	"board_get",
	"board_inbox",
	"board_list",
	"board_me",
	"board_standard",
	"board_subtasks",
	"memory_list",
	"memory_read",
	"projects",
	"routine_list",
	"runs",
	"state",
	"wake_list",
];

export type Row = {
	readonly key: string;
	readonly source: string;
	readonly text: string;
	readonly deliver: number;
	readonly conversation: string;
	readonly status: string;
	readonly result: string | null;
	readonly delivered: number;
};

export function rows(home: string, conversation?: string): Row[] {
	const db = new DatabaseSync(join(home, "spool.db"), { readOnly: true });
	try {
		const sql = "SELECT key, source, text, deliver, conversation, status, result, delivered FROM spool";
		const all = (conversation === undefined ? db.prepare(`${sql} ORDER BY seq`).all() : db.prepare(`${sql} WHERE conversation = ? ORDER BY seq`).all(conversation)) as Row[];
		return all.map((row) => ({ ...row }));
	} finally {
		db.close();
	}
}

export function gate() {
	let open!: () => void;
	const opened = new Promise<void>((resolve) => {
		open = resolve;
	});
	return { opened, open };
}
