import { defineTool, type ToolRegistration } from "@earendil-works/pi-durable";
import { obj, opt, str } from "@earendil-works/pi-schema";
import { Memory, MemoryRefused } from "../memory.ts";

export type MemoryDeps = {
	readonly store: Memory;
	readonly runningOf: (conversationId: number) => { readonly source: string; readonly key: string } | undefined;
};

const TIDY_KEY = /^routine-memory-tidy-\d+$/;

function reply(text: string, isError = false) {
	return { output: [{ type: "text" as const, text }], isError };
}

function guarded<T>(run: () => T) {
	try {
		return reply(JSON.stringify(run()));
	} catch (error) {
		if (error instanceof MemoryRefused) return reply(error.message, true);
		throw error;
	}
}

export function createMemoryTools(deps: MemoryDeps | undefined): ToolRegistration[] {
	const unconfigured = async () => reply("memory is not available right now.", true);
	if (deps === undefined) {
		const tool = (name: string, parameters: ReturnType<typeof obj>) =>
			defineTool({ name, description: "Memory is not configured.", parameters, execute: unconfigured });
		return [
			tool("memory_save", obj({ name: str(), description: str(), body: str(), source: str(), expires: opt(str()) })),
			tool("memory_forget", obj({ name: str() })),
			tool("memory_read", obj({ name: str() })),
			tool("memory_list", obj({})),
		];
	}
	const { store } = deps;
	const tidying = (conversationId: unknown) => {
		const running = deps.runningOf(Number(conversationId));
		return running?.source === "schedule" && TIDY_KEY.test(running.key);
	};
	return [
		defineTool({
			name: "memory_save",
			description:
				"Save or overwrite one memory by name. name is lowercase letters, digits and -. description is one line of at most 200 characters, shown in the index. body holds the detail. source is owner, wd, board or leader:<project id>; owner only when the owner said it on Telegram. expires is an optional date YYYY-MM-DD after which the line is hidden.",
			parameters: obj({ name: str(), description: str(), body: str(), source: str(), expires: opt(str()) }),
			replay: "safe",
			execute: async (args, api) => {
				if (args.source === "owner" && deps.runningOf(Number(api.conversationId))?.source !== "telegram") {
					return reply("source owner is refused here: only a message the owner wrote on Telegram can be saved as owner. Use wd, board or leader:<project id>.", true);
				}
				return guarded(() => {
					const saved = store.save(args, Date.now(), !tidying(api.conversationId));
					return { saved: saved.name, updated: saved.updated };
				});
			},
		}),
		defineTool({
			name: "memory_forget",
			description: "Delete one memory by name. Say so plainly when it did not exist.",
			parameters: obj({ name: str() }),
			replay: "safe",
			execute: async (args, api) =>
				guarded(() => ({ name: args.name, existed: store.forget(args.name, !tidying(api.conversationId)) })),
		}),
		defineTool({
			name: "memory_read",
			description: "Read one memory's full file: its fields and body. Use it before relying on details beyond the index line.",
			parameters: obj({ name: str() }),
			execute: async (args) =>
				guarded(() => {
					const memory = store.read(args.name);
					if (memory === undefined) throw new MemoryRefused(`no memory named ${JSON.stringify(args.name)}`);
					return memory;
				}),
		}),
		defineTool({
			name: "memory_list",
			description: "List every memory, expired ones included, newest first: name, description, source, updated, expires.",
			parameters: obj({}),
			execute: async () =>
				guarded(() => {
					const { memories, problems } = store.list();
					return {
						memories: memories.map(({ name, description, source, updated, expires }) => ({ name, description, source, updated, expires })),
						problems,
					};
				}),
		}),
	];
}
