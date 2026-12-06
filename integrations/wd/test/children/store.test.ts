import assert from "node:assert/strict";
import { join } from "node:path";
import { test } from "node:test";
import { Children, childIdOf, childLane } from "../../src/children.ts";
import { tempHome } from "../support.ts";
import { rows } from "./brain.ts";

function open() {
	const home = tempHome();
	return { home, store: Children.open(join(home, "spool.db")) };
}

const started = (store: Children, startKey: string, brief = `brief ${startKey}`) => {
	const result = store.startChild({ startKey, parent: "owner", brief }, 1_000);
	assert.ok(result.ok, result.ok ? "" : result.error);
	return result.value;
};

test("a start writes a working child and its brief row in child-<n>, and a replay by startKey returns the same child with no second row", () => {
	const { home, store } = open();
	try {
		const first = started(store, "task-call-1", "look at alpha");
		assert.deepEqual(
			[first.id, first.status, first.parent, first.brief, first.conversationId, first.stopRequested, first.endedAt],
			[1, "working", "owner", "look at alpha", null, false, null],
		);
		const again = started(store, "task-call-1", "a different brief");
		assert.deepEqual(again, first);
		assert.deepEqual(
			rows(home).map((row) => [row.key, row.conversation, row.source, row.deliver, row.status, row.text]),
			[["child-1-brief", "child-1", "session", 0, "pending", "[con 1 của wd, từ owner]\nlook at alpha"]],
		);
		assert.equal(childLane(first.id), "child-1");
		assert.equal(childIdOf("child-12"), 12);
		assert.equal(childIdOf("owner"), undefined);
	} finally {
		store.close();
	}
});

test("the sixth working child is refused naming the cap of five, a replay of a working start still returns its child, and a slot freed by a finish takes a new start", () => {
	const { home, store } = open();
	try {
		for (let n = 1; n <= 5; n++) started(store, `task-${n}`);
		const sixth = store.startChild({ startKey: "task-6", parent: "ops", brief: "one more" }, 2_000);
		assert.equal(sixth.ok, false);
		assert.match(sixth.ok ? "" : sixth.error, /^5 children are already working, the most allowed at once\./);
		assert.equal(started(store, "task-3").id, 3);
		assert.equal(store.list().length, 5);
		assert.equal(rows(home).length, 5);
		store.finish(2, "done", "x", 3_000);
		const next = started(store, "task-6");
		assert.equal(next.id, 6);
		assert.deepEqual(store.working().map((child) => child.id), [1, 3, 4, 5, 6]);
	} finally {
		store.close();
	}
});

test("finish records done or failed with the answer once, a stop request is taken only while working, and a stopped child takes no message", () => {
	const { home, store } = open();
	try {
		for (let n = 1; n <= 3; n++) started(store, `task-${n}`);
		store.finish(1, "done", "alpha is green", 5_000);
		store.finish(1, "failed", "late", 6_000);
		store.finish(2, "failed", "model_error", 7_000);
		assert.deepEqual(
			[store.get(1), store.get(2)].map((child) => [child?.status, child?.answer, child?.endedAt]),
			[
				["done", "alpha is green", 5_000],
				["failed", "model_error", 7_000],
			],
		);

		assert.equal(store.requestStop(1), false);
		assert.equal(store.requestStop(3), true);
		assert.deepEqual(store.stopRequested().map((child) => child.id), [3]);
		assert.equal(store.get(3)?.status, "working");
		store.markStopped(3, 8_000);
		assert.deepEqual([store.get(3)?.status, store.get(3)?.endedAt], ["stopped", 8_000]);
		assert.deepEqual(store.stopRequested(), []);
		assert.equal(store.requestStop(3), false);

		const refused = store.addMessage(3, "child-3-msg-a", "more", 9_000);
		assert.equal(refused.ok, false);
		assert.match(refused.ok ? "" : refused.error, /child 3 is stopped, not working/);
		assert.equal(rows(home, "child-3").length, 1);
	} finally {
		store.close();
	}
});

test("a message to a working child adds one row in its lane, a repeated key adds none, and a message to a finished or unknown child is refused", () => {
	const { home, store } = open();
	try {
		started(store, "task-1");
		started(store, "task-2");
		assert.ok(store.addMessage(1, "child-1-msg-a", "also beta", 2_000).ok);
		assert.ok(store.addMessage(1, "child-1-msg-a", "also beta", 2_000).ok);
		assert.deepEqual(
			rows(home, "child-1").map((row) => [row.key, row.text, row.deliver]),
			[
				["child-1-brief", "[con 1 của wd, từ owner]\nbrief task-1", 0],
				["child-1-msg-a", "also beta", 0],
			],
		);
		store.finish(2, "done", "x", 3_000);
		const done = store.addMessage(2, "child-2-msg-a", "late", 4_000);
		assert.match(done.ok ? "" : done.error, /child 2 is done, not working: it takes no message/);
		const unknown = store.addMessage(9, "child-9-msg-a", "?", 4_000);
		assert.match(unknown.ok ? "" : unknown.error, /no child 9/);
		assert.equal(rows(home, "child-2").length, 1);
	} finally {
		store.close();
	}
});
