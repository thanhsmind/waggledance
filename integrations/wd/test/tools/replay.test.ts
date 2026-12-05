import assert from "node:assert/strict";
import { join } from "node:path";
import { test } from "node:test";
import { corrFor } from "../../src/tools/index.ts";
import type { McpResult } from "../../src/tools/mcp.ts";
import { kill, spawnTs, until } from "../support.ts";
import { answerAfterTool, callTool, openScratch, openWd, PROJECT, type ToolSeen } from "./scratch.ts";

const scratch = openScratch();

async function crashIn(home: string, requestId: string, tool: string, args: Record<string, unknown>, callId: string) {
	const child = spawnTs(join(import.meta.dirname, "fixtures", "crash-in-call.ts"), [], {
		WD_HOME: home,
		WD_TOOL: tool,
		WD_ARGS: JSON.stringify(args),
		WD_CALL_ID: callId,
		WD_REQUEST_ID: requestId,
		WD_TEXT: `call ${tool}`,
	});
	const calledLine = () => child.stdout.find((line) => line.startsWith('{"called"'));
	try {
		await until(() => calledLine() !== undefined || child.child.exitCode !== null, `the ${tool} call to reach waggledance`, 30000);
	} finally {
		await kill(child);
	}
	const line = calledLine();
	assert.ok(line !== undefined, `the crash child made its ${tool} call: ${child.stderr.join("\n")}`);
	return (JSON.parse(line) as { result: McpResult }).result;
}

async function reopen(home: string, requestId: string) {
	const seen: ToolSeen[] = [];
	const before = scratch.spyCalls().length;
	const wd = await openWd(home, [answerAfterTool(seen)]);
	try {
		const settled = await wd.ask(`call again`, requestId);
		assert.equal(settled.status, "done", `the reopened run answers: ${JSON.stringify(settled)} ${wd.reports.join(",")}`);
	} finally {
		await wd.close();
	}
	assert.equal(seen.length, 1, "the model saw one tool result after the reopen");
	return { seen: seen[0] as ToolSeen, calls: scratch.spyCalls().slice(before) };
}

test("a handoff cut off by a crash reruns on reopen with the same call id and leaves one run in waggledance runs", async (t) => {
	const home = scratch.wdHome("handoff-crash");
	const callId = "call-handoff-crash";
	const corr = corrFor(callId);
	const task = "viết README cho throwaway";

	const first = await crashIn(home, "handoff-crash#1", "handoff", { project: PROJECT, task }, callId);
	assert.equal(first.isError, false, first.text);
	assert.equal(first.structured?.duplicate, false);

	const { seen, calls } = await reopen(home, "handoff-crash#1");
	t.diagnostic(`pi-durable after a crash in handoff: ${calls.length === 0 ? "interrupted" : "reran"}; model saw: ${seen.text}`);

	assert.deepEqual(
		calls.map((call) => [call.tool, call.args.request_id]),
		[["waggledance_dispatch", corr]],
		"the reopen reran handoff once with the corr of the same call id",
	);
	assert.equal(seen.isError, false, seen.text);
	assert.match(seen.text, new RegExp(`^corr ${corr}\\. request already accepted as run ${String(first.structured?.run_id)}`));
	assert.deepEqual(
		scratch.runs().filter((run) => (run as { task_summary?: string }).task_summary === task).map((run) => run.id),
		[first.structured?.run_id],
	);
	assert.deepEqual(
		scratch.runRows().filter((run) => run.request_id === corr).map((run) => run.id),
		[first.structured?.run_id],
	);
});

test("a reply cut off by a crash is not rerun on reopen: pi-durable returns interrupted and one leader run stays", async (t) => {
	const home = scratch.wdHome("reply-crash");
	const parentCall = "call-reply-parent";
	const corr = corrFor(parentCall);
	const parentSeen: ToolSeen[] = [];
	const parent = await openWd(home, [callTool("handoff", { project: PROJECT, task: "hỏi lại chủ" }, parentCall), answerAfterTool(parentSeen)]);
	try {
		assert.equal((await parent.ask("giao việc", "reply-parent#1")).status, "done");
	} finally {
		await parent.close();
	}
	assert.equal(parentSeen[0]?.isError, false, parentSeen[0]?.text);
	scratch.giveLeader(corr, "agent-throwaway");

	const first = await crashIn(home, "reply-crash#1", "reply", { corr, text: "dùng bản thứ hai" }, "call-reply-crash");
	assert.equal(first.isError, false, first.text);
	const leaderRuns = () => scratch.runRows().filter((run) => run.request_id?.startsWith(`${corr}:`));
	assert.deepEqual(
		leaderRuns().map((run) => run.request_id),
		[`${corr}:1`],
	);

	const { seen, calls } = await reopen(home, "reply-crash#1");
	const behavior = calls.length === 0 ? "interrupted" : "reran";
	t.diagnostic(`pi-durable after a crash in reply: ${behavior}; model saw: ${seen.text}; details: ${JSON.stringify(seen.details)}`);

	assert.equal(behavior, "interrupted");
	assert.deepEqual(calls, []);
	assert.equal(seen.isError, true);
	assert.match(seen.text, /interrupt/i);
	assert.deepEqual(
		leaderRuns().map((run) => [run.request_id, run.caller]),
		[[`${corr}:1`, "openclaw:wd"]],
	);
});
