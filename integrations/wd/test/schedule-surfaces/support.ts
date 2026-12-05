import type { FauxResponseStep } from "@earendil-works/pi-ai/providers/faux";
import type { SubmissionId } from "@earendil-works/pi-durable";
import assert from "node:assert/strict";
import { mkdirSync } from "node:fs";
import { join } from "node:path";
import { context, openWdHarness } from "../../src/harness.ts";
import { Schedule } from "../../src/schedule.ts";
import { type Conversation, Spool } from "../../src/spool.ts";
import type { McpCall } from "../../src/tools/mcp.ts";
import { fakeModel } from "../support.ts";
import { MODEL } from "../tools/scratch.ts";

export type McpSeen = { readonly tool: string; readonly args: Record<string, unknown>; readonly env: Record<string, string> };

export async function openScheduled(home: string, steps: FauxResponseStep[]) {
	mkdirSync(home, { recursive: true });
	const { models } = fakeModel(steps);
	const spool = Spool.open(join(home, "spool.db"));
	const schedule = Schedule.open(join(home, "spool.db"));
	const mcp: McpSeen[] = [];
	const waggledance: McpCall = async (tool, args, env) => {
		mcp.push({ tool, args, env });
		return { text: "request accepted as run r-1", structured: { run_id: "r-1", duplicate: false }, isError: false };
	};
	const wd = await openWdHarness({ home, model: MODEL, models, spool, schedule, waggledance, onFailure: () => {}, onReport: () => {} });
	return {
		spool,
		schedule,
		mcp,
		ask: async (lane: Conversation, text: string, requestId: string) => {
			const submitted = await wd[lane].submit({ type: "input", content: text, requestId }, context);
			const submission = await wd.harness.submission(Number(submitted.id) as SubmissionId, context);
			assert.ok(submission !== undefined, "the submission exists");
			const settled = await submission.wait(context);
			assert.equal(settled.status, "done", JSON.stringify(settled));
		},
		close: async () => {
			await wd.close();
			schedule.close();
			spool.close();
		},
	};
}
