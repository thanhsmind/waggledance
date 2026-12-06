import assert from "node:assert/strict";
import { join } from "node:path";
import { test } from "node:test";
import { startWd, type Wd } from "../../src/app.ts";
import { Children } from "../../src/children.ts";
import { clearOutage } from "../../src/outage.ts";
import { Spool } from "../../src/spool.ts";
import { config, fakeModel, fakeTelegram, type FakeTelegram, message, OWNER, tempHome, timing, until } from "../support.ts";
import { modelError, USAGE_LIMIT } from "../outage/support.ts";
import { callTool } from "../tools/scratch.ts";
import { brain, D1_TOOLS, gate, held, isChild, lastText, type Reply, type Request, rows, toolResult } from "./brain.ts";

type Scene = {
	readonly home: string;
	readonly telegram: FakeTelegram;
	readonly spool: Spool;
	readonly children: Children;
	readonly requests: Request[];
	readonly results: { readonly isError: boolean; readonly text: string }[];
	wd: Wd;
	restart(answer: (request: Request) => Reply): Promise<Request[]>;
	ask(update: number, text: string): Promise<void>;
	close(): Promise<void>;
};

async function scene(answer: (request: Request) => Reply): Promise<Scene> {
	const home = tempHome();
	const telegram = await fakeTelegram([]);
	const results: Scene["results"] = [];
	const recorded = (inner: (request: Request) => Reply) => (request: Request) => {
		const result = toolResult(request);
		if (result !== undefined) results.push(result);
		return inner(request);
	};
	const start = async (next: (request: Request) => Reply) => {
		const mind = brain(recorded(next));
		const { models } = fakeModel(mind.steps);
		return { mind, wd: await startWd({ config: config(home, telegram.api), models, log: () => {}, fetch, timing }) };
	};
	const first = await start(answer);
	const spool = Spool.open(join(home, "spool.db"));
	const children = Children.open(join(home, "spool.db"));
	let update = 0;
	const self: Scene = {
		home,
		telegram,
		spool,
		children,
		requests: first.mind.requests,
		results,
		wd: first.wd,
		restart: async (next) => {
			await self.wd.stop();
			const again = await start(next);
			self.wd = again.wd;
			return again.mind.requests;
		},
		ask: async (id, text) => {
			update = id;
			telegram.updates.push(message(id, OWNER, text));
			await until(() => spool.get(`tg-${update}`)?.status === "done", `the owner row ${text}`);
		},
		close: async () => {
			spool.close();
			children.close();
			await self.wd.stop();
			await telegram.close();
		},
	};
	return self;
}

const owner = (request: Request) => !isChild(request);
const said = (request: Request, text: string) => lastText(request) === text;
const reportsIn = (home: string, lane = "owner") => rows(home, lane).filter((row) => row.source === "child");

function ownerTasks(request: Request, onReport: (text: string) => string = () => "đã báo anh") {
	const text = lastText(request);
	if (toolResult(request) !== undefined) return `tool: ${toolResult(request)?.text}`;
	const start = /^start (.*)$/s.exec(text);
	if (start !== null) return callTool("task", { action: "start", brief: start[1] }, `start-${start[1]}`);
	const msg = /^msg (\d+) (.*)$/s.exec(text);
	if (msg !== null) return callTool("task", { action: "message", id: Number(msg[1]), text: msg[2] }, `msg-${request.first}-${text}`);
	const stop = /^stop (\d+)$/.exec(text);
	if (stop !== null) return callTool("task", { action: "stop", id: Number(stop[1]) }, `stop-${text}`);
	if (text.startsWith("[con ")) return onReport(text);
	return `wd: ${text}`;
}

test("a child started from the owner lane runs its brief in child-1 with only the read tools while an owner row is answered, and its answer lands as one delivered [con 1 xong] row in owner with nothing sent from the child lane", async () => {
	const release = gate();
	const s = await scene((request) => {
		if (owner(request)) return ownerTasks(request, (text) => (text.includes("alpha is green") ? "Anh ơi, alpha đang xanh." : "?"));
		if (said(request, "[con 1 của wd, từ owner]\nlook at alpha")) return callTool("task", { action: "start", brief: "grandchild" }, "grand");
		return held(request.signal, release.opened).then(() => "alpha is green");
	});
	try {
		await s.ask(1, "start look at alpha");
		assert.deepEqual(JSON.parse(s.results[0]?.text ?? ""), { id: 1, status: "working" });
		await until(() => s.spool.get("child-1-brief")?.status === "running" && s.requests.some((request) => isChild(request) && toolResult(request) !== undefined), "the child to hold its brief");

		await s.ask(2, "how are you");
		assert.equal(s.spool.get("child-1-brief")?.status, "running");
		assert.equal(s.children.get(1)?.status, "working");

		release.open();
		await until(() => s.children.get(1)?.status === "done", "the child to finish");
		await until(() => reportsIn(s.home)[0]?.delivered === 1, "the report row to be delivered");

		const reports = reportsIn(s.home);
		assert.deepEqual(
			reports.map((row) => [row.key.startsWith("child-1-report-"), row.text, row.deliver, row.status, row.result]),
			[[true, "[con 1 xong]\nalpha is green", 1, "done", "Anh ơi, alpha đang xanh."]],
		);
		assert.deepEqual(s.telegram.texts(), ['tool: {"id":1,"status":"working"}', "wd: how are you", "Anh ơi, alpha đang xanh."]);
		assert.deepEqual(
			rows(s.home, "child-1").map((row) => [row.key, row.deliver, row.delivered, row.status]),
			[["child-1-brief", 0, 0, "done"]],
		);
		assert.deepEqual([s.children.get(1)?.answer, s.children.list().length], ["alpha is green", 1]);

		const childRequests = s.requests.filter((request) => isChild(request, 1));
		assert.ok(childRequests.length >= 2);
		for (const request of childRequests) assert.deepEqual(request.tools, D1_TOOLS);
		const grand = childRequests.map(toolResult).find((result) => result !== undefined);
		assert.equal(grand?.isError, true);
		assert.match(grand?.text ?? "", /Tool task is not available/);

		const ownerRequests = s.requests.filter(owner);
		for (const request of ownerRequests) for (const tool of ["handoff", "task"]) assert.ok(request.tools.includes(tool), `owner offers ${tool}`);

		s.spool.insert({ key: "board-1", source: "board", text: "ops look", deliver: false, conversation: "ops" });
		await until(() => s.spool.get("board-1")?.status === "done", "the ops row");
		const opsRequest = s.requests.find((request) => request.first === "ops look");
		for (const tool of ["handoff", "task"]) assert.ok(opsRequest?.tools.includes(tool), `ops offers ${tool}`);

		await s.ask(3, "msg 1 are you there");
		assert.equal(s.results.at(-1)?.isError, true);
		assert.match(s.results.at(-1)?.text ?? "", /child 1 is done, not working: it takes no message/);
		assert.equal(rows(s.home, "child-1").length, 1);
	} finally {
		release.open();
		await s.close();
	}
});

test("a child answering [im lặng] adds no row, an empty answer reports (trống), a failed run gives one [con <n> lỗi: ...] row, and a report wd answers [im lặng] sends nothing to Telegram", async () => {
	const s = await scene((request) => {
		if (owner(request)) return ownerTasks(request, () => "[im lặng]");
		if (isChild(request, 1)) return "[im lặng]";
		if (isChild(request, 2)) return "";
		return modelError("boom from the child");
	});
	try {
		await s.ask(1, "start quiet");
		await until(() => s.children.get(1)?.status === "done", "the quiet child");
		await s.ask(2, "start empty");
		await until(() => s.children.get(2)?.status === "done", "the empty child");
		await s.ask(3, "start broken");
		await until(() => s.children.get(3)?.status === "failed", "the failed child");
		await until(() => reportsIn(s.home).length === 2 && reportsIn(s.home).every((row) => row.delivered === 1), "both reports to settle");

		assert.deepEqual(
			reportsIn(s.home).map((row) => [row.key.replace(/-\d+$/, ""), row.text, row.status, row.result]),
			[
				["child-2-report", "[con 2 xong]\n(trống)", "done", "[im lặng]"],
				["child-3-failed", "[con 3 lỗi: model_error]", "done", "[im lặng]"],
			],
		);
		assert.deepEqual(
			s.children.list().map((child) => [child.id, child.status, child.answer]),
			[
				[1, "done", "[im lặng]"],
				[2, "done", ""],
				[3, "failed", "model_error"],
			],
		);
		for (const text of s.telegram.texts()) assert.ok(!["[im lặng]", "(trống)"].some((quiet) => text.includes(quiet)), `${text} reached Telegram`);
		assert.ok(!s.telegram.texts().some((text) => text.includes("[con ")));
	} finally {
		await s.close();
	}
});

test("a message queued behind a finished brief keeps the child working and is still accepted, and each child run reports once", async () => {
	const brief = gate();
	const first = gate();
	const s = await scene((request) => {
		if (owner(request)) return ownerTasks(request);
		const text = lastText(request);
		if (text.startsWith("[con 1 của wd")) return held(request.signal, brief.opened).then(() => "alpha");
		if (text === "[wd nhắn con 1]\nalso beta") return held(request.signal, first.opened).then(() => "beta");
		return `seen ${text}`;
	});
	try {
		await s.ask(1, "start alpha");
		await until(() => s.spool.get("child-1-brief")?.status === "running", "the brief to run");
		await s.ask(2, "msg 1 also beta");
		assert.match(s.results.at(-1)?.text ?? "", /"message":"queued","lane":"child-1"/);
		brief.open();
		await until(() => s.spool.get("child-1-brief")?.status === "done", "the brief to finish");
		await until(() => rows(s.home, "child-1")[1]?.status === "running", "the message to run");
		assert.deepEqual([s.children.get(1)?.status, s.children.get(1)?.answer], ["working", "alpha"]);
		assert.deepEqual(reportsIn(s.home).map((row) => row.text), ["[con 1 xong]\nalpha"]);

		await s.ask(3, "msg 1 and gamma");
		assert.equal(s.results.at(-1)?.isError, false, s.results.at(-1)?.text);
		first.open();
		await until(() => s.children.get(1)?.status === "done", "the child to finish");
		assert.deepEqual(reportsIn(s.home).map((row) => row.text), ["[con 1 xong]\nalpha", "[con 1 xong]\nbeta", "[con 1 xong]\nseen [wd nhắn con 1]\nand gamma"]);
		assert.equal(s.children.get(1)?.answer, "seen [wd nhắn con 1]\nand gamma");
	} finally {
		brief.open();
		first.open();
		await s.close();
	}
});

test("a held child row keeps the child working with no report", async () => {
	const s = await scene((request) => (owner(request) ? ownerTasks(request) : modelError(USAGE_LIMIT)));
	try {
		await s.ask(1, "start alpha");
		await until(() => s.spool.get("child-1-brief")?.attempt === 2, "the brief to be held");
		await new Promise((resolve) => setTimeout(resolve, 200));
		assert.equal(s.spool.get("child-1-brief")?.status, "pending");
		assert.equal(s.children.get(1)?.status, "working");
		assert.deepEqual(reportsIn(s.home), []);
	} finally {
		await s.close();
	}
});

test("a stop request aborts a child with a running brief and a queued message, marks it stopped and adds no row to owner", async () => {
	const never = gate();
	const aborted: unknown[] = [];
	const s = await scene((request) => {
		if (owner(request)) return ownerTasks(request);
		return held(request.signal, never.opened).catch((reason: unknown) => {
			aborted.push(reason);
			throw reason;
		});
	});
	try {
		await s.ask(1, "start alpha");
		await until(() => s.spool.get("child-1-brief")?.status === "running", "the brief to run");
		await s.ask(2, "msg 1 also beta");
		await s.ask(3, "stop 1");
		assert.deepEqual(JSON.parse(s.results.at(-1)?.text ?? ""), { id: 1, stop: "queued" });
		await until(() => s.children.get(1)?.status === "stopped", "the child to stop");
		await until(() => aborted.length === 1, "the child run to be aborted");
		await until(() => rows(s.home, "child-1").every((row) => row.status === "failed"), "the child rows to fail");
		await new Promise((resolve) => setTimeout(resolve, 200));
		assert.equal(rows(s.home, "child-1").length, 2);
		assert.deepEqual(reportsIn(s.home), []);
		assert.equal(s.children.get(1)?.answer, null);
		await s.ask(4, "stop 1");
		assert.match(s.results.at(-1)?.text ?? "", /child 1 is stopped, not working: nothing to stop/);
	} finally {
		never.open();
		await s.close();
	}
});

test("restarting wd with a working child runs its queued row and reports once, and the resumed child still sees only the read tools with task refused", async () => {
	const s = await scene((request) => (owner(request) ? ownerTasks(request) : modelError(USAGE_LIMIT)));
	try {
		await s.ask(1, "start alpha");
		await until(() => s.spool.get("child-1-brief")?.attempt === 2, "the brief to be held");
		assert.notEqual(s.children.get(1)?.conversationId, null);
		const after = await s.restart((request) => {
			if (owner(request)) return ownerTasks(request, () => "alpha xong");
			return toolResult(request) === undefined ? callTool("task", { action: "start", brief: "grandchild" }, "grand-after") : "alpha after restart";
		});
		clearOutage(s.spool);
		await until(() => s.children.get(1)?.status === "done", "the child to finish after restart");
		await until(() => reportsIn(s.home)[0]?.delivered === 1, "the report to be delivered");
		await new Promise((resolve) => setTimeout(resolve, 200));
		assert.deepEqual(reportsIn(s.home).map((row) => row.text), ["[con 1 xong]\nalpha after restart"]);
		assert.equal(s.telegram.texts().filter((text) => text === "alpha xong").length, 1);
		const child = after.filter((request) => isChild(request, 1));
		assert.ok(child.length >= 2);
		for (const request of child) assert.deepEqual(request.tools, D1_TOOLS);
		const grand = child.map(toolResult).find((result) => result !== undefined);
		assert.match(grand?.text ?? "", /Tool task is not available/);
		assert.equal(s.children.list().length, 1);
	} finally {
		await s.close();
	}
});

test("a failed child run fails the rows queued behind it and runs no turn for them", async () => {
	const brief = gate();
	const s = await scene((request) => {
		if (owner(request)) return ownerTasks(request);
		const text = lastText(request);
		if (text.startsWith("[con 1 của wd")) return brief.opened.then(() => modelError("boom"));
		return `seen ${text}`;
	});
	try {
		await s.ask(1, "start alpha");
		await until(() => s.spool.get("child-1-brief")?.status === "running", "the brief to run");
		await s.ask(2, "msg 1 also beta");
		await new Promise((resolve) => setTimeout(resolve, 200));
		assert.equal(rows(s.home, "child-1").find((row) => row.key.includes("-msg-"))?.status, "pending");
		brief.open();
		await until(() => s.children.get(1)?.status === "failed", "the child to fail");
		await until(() => rows(s.home, "child-1").every((row) => row.status === "failed"), "the lane rows to fail");
		assert.equal(rows(s.home, "child-1").length, 2);
		assert.ok(!s.requests.some((request) => isChild(request, 1) && lastText(request).includes("also beta")));
	} finally {
		brief.open();
		await s.close();
	}
});

test("a message queued behind a running brief runs after it and each reports once", async () => {
	const brief = gate();
	const s = await scene((request) => {
		if (owner(request)) return ownerTasks(request);
		const text = lastText(request);
		if (text.startsWith("[con 1 của wd")) return brief.opened.then(() => "brief answer");
		return `msg answer`;
	});
	try {
		await s.ask(1, "start alpha");
		await until(() => s.spool.get("child-1-brief")?.status === "running", "the brief to run");
		await s.ask(2, "msg 1 also beta");
		await new Promise((resolve) => setTimeout(resolve, 200));
		assert.equal(rows(s.home, "child-1").find((row) => row.key.includes("-msg-"))?.status, "pending");
		assert.equal(s.children.get(1)?.status, "working");
		brief.open();
		await until(() => s.children.get(1)?.status === "done", "the child to finish");
		assert.deepEqual(rows(s.home, "child-1").map((row) => row.status), ["done", "done"]);
		assert.deepEqual(reportsIn(s.home).map((row) => row.text), ["[con 1 xong]\nbrief answer", "[con 1 xong]\nmsg answer"]);
	} finally {
		brief.open();
		await s.close();
	}
});
