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
import { WD_PROMPT } from "./prompt.ts";
import type { Spool } from "./spool.ts";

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

export const WdExtension = defineExtension({
	name: "wd",
	sections: [section("wd", () => WD_PROMPT, { tag: false })],
});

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
}): Promise<WdHarness> {
	const registry = createRegistry();
	registry.install(WdExtension);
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
