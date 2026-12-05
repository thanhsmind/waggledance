import assert from "node:assert/strict";
import { test } from "node:test";
import { startWd } from "../../src/app.ts";
import { corrFor } from "../../src/tools/index.ts";
import { config, fakeModel, fakeTelegram, message, OWNER, timing, until } from "../support.ts";
import { answerAfterTool, callTool, openScratch, openWd, PROJECT, type ToolSeen } from "./scratch.ts";

const scratch = openScratch();

async function oneToolCall(name: string, tool: string, args: Record<string, unknown>, callId: string) {
	const seen: ToolSeen[] = [];
	const before = scratch.spyCalls().length;
	const wd = await openWd(scratch.wdHome(name), [callTool(tool, args, callId), answerAfterTool(seen)]);
	try {
		assert.equal((await wd.ask(`call ${tool}`, `${name}#1`)).status, "done");
	} finally {
		await wd.close();
	}
	assert.equal(seen.length, 1);
	return { seen: seen[0] as ToolSeen, calls: scratch.spyCalls().slice(before) };
}

test("permit without req_id is refused as an error result and never runs waggledance", async () => {
	const runsBefore = scratch.runRows().length;
	const { seen, calls } = await oneToolCall("permit", "permit", { answer: "allow", corr: "t-000000" }, "call-permit");
	assert.equal(seen.isError, true);
	assert.match(seen.text, /req_id/);
	assert.match(seen.text, /Nothing was sent/);
	assert.deepEqual(calls, []);
	assert.equal(scratch.runRows().length, runsBefore);
});

test("a handoff to an unregistered project returns waggledance's error as text and queues no run", async () => {
	const callId = "call-ghost";
	const runsBefore = scratch.runs().length;
	const { seen, calls } = await oneToolCall("ghost", "handoff", { project: "ghost-project", task: "không ai nhận" }, callId);
	assert.deepEqual(
		calls.map((call) => [call.tool, call.args.project]),
		[["waggledance_dispatch", "ghost-project"]],
	);
	assert.equal(seen.isError, true);
	assert.equal(seen.text, "project not found: ghost-project");
	assert.equal(scratch.runs().length, runsBefore);
	assert.deepEqual(
		scratch.runRows().filter((run) => run.request_id === corrFor(callId)),
		[],
	);
	assert.equal(scratch.taskOrigin(corrFor(callId)), undefined);
});

test("a handoff asked for in the owner's Telegram chat queues one leader run with caller openclaw:wd and origin telegram", async () => {
	const callId = "call-telegram-handoff";
	const corr = corrFor(callId);
	const task = "viết README";
	const seen: ToolSeen[] = [];
	const telegram = await fakeTelegram([message(1, OWNER, `giao cho ${PROJECT}: ${task}`)]);
	const { models } = fakeModel([callTool("handoff", { project: PROJECT, task }, callId), answerAfterTool(seen)]);
	const before = scratch.spyCalls().length;
	const wd = await startWd({ config: config(scratch.wdHome("telegram"), telegram.api), models, log: () => {}, fetch, timing });
	try {
		await until(() => telegram.texts().length === 1, "wd's answer in the owner chat", 30000);
	} finally {
		await wd.stop();
		await telegram.close();
	}
	const calls = scratch.spyCalls().slice(before);
	assert.deepEqual(
		calls.map((call) => ({ tool: call.tool, caller: call.caller, origin: call.origin, args: call.args })),
		[
			{
				tool: "waggledance_dispatch",
				caller: "wd",
				origin: "telegram",
				args: { project: PROJECT, task, leader: true, request_id: corr },
			},
		],
	);
	assert.match(corr, /^t-[0-9a-f]{6}$/);
	const runs = scratch.runRows().filter((run) => run.request_id === corr);
	assert.deepEqual(
		runs.map((run) => [run.project_id, run.caller]),
		[[PROJECT, "openclaw:wd"]],
	);
	assert.equal(scratch.taskOrigin(corr), "telegram");
	assert.ok(scratch.runs().some((run) => run.id === runs[0]?.id));
	assert.equal(seen[0]?.isError, false);
	assert.match(telegram.texts()[0] ?? "", new RegExp(`^corr ${corr}\\. queued run ${runs[0]?.id}`));
});
