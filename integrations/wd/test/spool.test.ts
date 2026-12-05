import assert from "node:assert/strict";
import { mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { Spool } from "../src/spool.ts";

const open = () => Spool.open(join(mkdtempSync(join(tmpdir(), "wd-spool-")), "spool.db"));
const row = (key: string, deliver = true) => ({ key, source: "test", text: key, deliver, conversation: "owner" as const });

test("inserting the same key twice leaves one row", () => {
	const spool = open();
	assert.equal(spool.insert(row("k1")), true);
	assert.equal(spool.insert(row("k1")), false);
	assert.equal(spool.runnable().length, 1);
	spool.close();
});

test("rows run in insert order", () => {
	const spool = open();
	for (const key of ["b", "a", "c"]) spool.insert(row(key));
	assert.deepEqual(spool.runnable().map((r) => r.key), ["b", "a", "c"]);
	spool.close();
});

test("a finished row is no longer runnable and keeps its result", () => {
	const spool = open();
	spool.insert(row("k1"));
	const [first] = spool.runnable();
	assert.ok(first);
	spool.markRunning(first.seq, "5");
	spool.finish(first.seq, "done", "answer");
	assert.equal(spool.runnable().length, 0);
	assert.equal(spool.get("k1")?.result, "answer");
	assert.equal(spool.undelivered().length, 1);
	spool.setDelivered(first.seq, 1);
	assert.equal(spool.undelivered().length, 0);
	spool.close();
});

test("a deliver-off row is never listed as undelivered", () => {
	const spool = open();
	spool.insert(row("quiet", false));
	const [first] = spool.runnable();
	assert.ok(first);
	spool.finish(first.seq, "done", "answer");
	assert.equal(spool.undelivered().length, 0);
	spool.close();
});

test("the offset only moves forward", () => {
	const spool = open();
	assert.equal(spool.offset(), undefined);
	spool.advanceOffset(10);
	spool.advanceOffset(4);
	assert.equal(spool.offset(), 10);
	spool.close();
});

test("an outbox part is recorded once per submission and index", () => {
	const spool = open();
	assert.equal(spool.hasPart("9", 0), false);
	spool.recordPart("9", 0);
	spool.recordPart("9", 0);
	assert.equal(spool.hasPart("9", 0), true);
	assert.equal(spool.hasPart("9", 1), false);
	spool.close();
});

test("abandon marks only a pending or running row, and a finished row stays unmarked", () => {
	const spool = Spool.open(join(mkdtempSync(join(tmpdir(), "wd-spool-")), "spool.db"));
	try {
		spool.insert({ key: "a", source: "board", text: "t", deliver: false, conversation: "ops" });
		spool.insert({ key: "b", source: "board", text: "t", deliver: false, conversation: "ops" });
		const b = spool.get("b");
		assert.ok(b);
		spool.finish(b.seq, "done", "xong");
		assert.equal(spool.abandon("b"), false);
		assert.equal(spool.abandon("a"), true);
		assert.deepEqual(spool.latePending(5), []);
		const a = spool.get("a");
		assert.ok(a);
		spool.finish(a.seq, "done", "muộn");
		assert.deepEqual(spool.latePending(5).map((row) => row.key), ["a"]);
		spool.markLatePosted("a");
		assert.deepEqual(spool.latePending(5), []);
	} finally {
		spool.close();
	}
});
