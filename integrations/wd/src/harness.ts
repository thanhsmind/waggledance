import { BACKGROUND_CONTEXT } from "@earendil-works/chord/context";
import type { Models } from "@earendil-works/pi-ai/models";
import {
	type Conversation,
	type ConversationId,
	createRegistry,
	defineExtension,
	Harness,
	type HarnessSettings,
	section,
	type SettledSubmissionRecord,
} from "@earendil-works/pi-durable";
import { openNodeSqliteStorage } from "@earendil-works/pi-durable/storage/sqlite/node";
import { join } from "node:path";
import { type BoardCall, BoardNotConfigured } from "./board.ts";
import { WD_PROMPT } from "./prompt.ts";
import type { Schedule } from "./schedule.ts";
import type { Conversation as Lane, Spool } from "./spool.ts";
import { type McpCall, spawnWaggledance } from "./tools/mcp.ts";
import { createWdTools, type Origin, originFromSource } from "./tools/index.ts";
import type { ScheduleDeps } from "./tools/schedule.ts";

export const context = BACKGROUND_CONTEXT;

export const COMPACTION = {
	enabled: true,
	reserveTokens: 32768,
	keepRecentTokens: 24000,
	backgroundTokens: 65536,
} as const;

const SETTINGS: HarnessSettings = {
	compaction: COMPACTION,
	afterFailedRun: "continue",
};

const NO_BOARD: BoardCall = () => Promise.reject(new BoardNotConfigured());

export function wdExtension(
	call: McpCall,
	originOf: (conversationId: number) => Origin,
	board: BoardCall = NO_BOARD,
	schedule?: ScheduleDeps,
) {
	return defineExtension({
		name: "wd",
		sections: [section("wd", () => WD_PROMPT, { tag: false })],
		tools: createWdTools({ call, originOf, board, ...(schedule === undefined ? {} : { schedule }) }),
	});
}

export type WdHarness = {
	readonly harness: Harness;
	readonly owner: Conversation;
	readonly ops: Conversation;
	close(): Promise<void>;
};

export function parseModel(model: string): { provider: string; modelId: string } {
	const slash = model.indexOf("/");
	return { provider: model.slice(0, slash), modelId: model.slice(slash + 1) };
}

export async function openWdHarness(options: {
	readonly home: string;
	readonly model: string;
	readonly models: Models;
	readonly spool: Spool;
	readonly onFailure: (error: unknown) => void;
	readonly onReport: (kind: string) => void;
	readonly waggledance?: McpCall;
	readonly board?: BoardCall;
	readonly schedule?: Schedule;
}): Promise<WdHarness> {
	const ids = new Map<number, Lane>();
	const laneOf = (conversationId: number): Lane => ids.get(conversationId) ?? "owner";
	const originOf = (conversationId: number): Origin => {
		const lane = laneOf(conversationId);
		const running = options.spool.runnable().find((row) => row.status === "running" && row.conversation === lane);
		return originFromSource(running?.source, lane);
	};
	const registry = createRegistry();
	const schedule = options.schedule === undefined ? undefined : { store: options.schedule, laneOf };
	registry.install(wdExtension(options.waggledance ?? spawnWaggledance, originOf, options.board, schedule));
	const storage = await openNodeSqliteStorage(join(options.home, "pi.sqlite"));
	const harness = await Harness.open(
		storage,
		{
			models: options.models,
			registry,
			settings: SETTINGS,
			onReport: (report) => options.onReport(report.kind),
		},
		context,
	);
	void harness.closed.then((end) => {
		if (end.kind === "failed") options.onFailure(end.error);
	});
	const agent = { model: parseModel(options.model) };
	const owner = await harness.root(context, { agent });
	await owner.configure(agent, context);
	const opsId = options.spool.meta("ops_conversation");
	const existing = opsId === undefined ? undefined : await harness.conversation(Number(opsId) as ConversationId, context);
	const ops = existing ?? (await harness.createConversation({ ownership: { kind: "ownerless" }, agent }, context));
	if (opsId === undefined || existing === undefined) options.spool.setMeta("ops_conversation", String(ops.id));
	await ops.configure(agent, context);
	ids.set(Number(owner.id), "owner");
	ids.set(Number(ops.id), "ops");
	harness.resume();
	return {
		harness,
		owner,
		ops,
		close: () => harness.close(context),
	};
}

export async function answerText(conversation: Conversation, settled: SettledSubmissionRecord): Promise<string> {
	if (settled.status !== "done" || settled.answer === undefined) return "";
	const page = await conversation.entries(
		{ minEntryId: settled.answer, maxEntryId: settled.answer },
		1,
		undefined,
		context,
	);
	const message = page.items[0]?.model?.[0];
	if (message === undefined || message.role !== "assistant") return "";
	return message.content
		.flatMap((block) => (block.type === "text" ? [block.text] : []))
		.join("")
		.trim();
}
