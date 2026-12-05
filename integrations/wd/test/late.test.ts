import assert from "node:assert/strict";
import { test } from "node:test";
import { runSubmit } from "../src/agent.ts";
import { Spool } from "../src/spool.ts";
import { tempHome, withSpool } from "./support.ts";
import { join } from "node:path";

const env = (home: string) => ({ env: { WD_HOME: home, WD_AGENT_WAIT_SECS: "0.3" }, pollMs: 20 });

test("a board waiter that times out marks its row abandoned and exits non-zero", async () => {
	const home = tempHome();
	const exit = await runSubmit(["--key", "m1", "--source", "board", "--wait"], "hỏi", env(home));
	assert.equal(exit.code, 1);
	assert.equal(withSpool(home, (spool) => spool.abandon("m1")), false);
	const writer = Spool.open(join(home, "spool.db"));
	try {
		const row = writer.get("m1");
		assert.ok(row);
		writer.finish(row.seq, "done", "muộn");
		assert.deepEqual(writer.latePending(5).map((late) => late.key), ["m1"]);
	} finally {
		writer.close();
	}
});

test("a waiter that loses the race to a finished row prints the result and exits 0", async () => {
	const home = tempHome();
	const writer = Spool.open(join(home, "spool.db"));
	writer.insert({ key: "m2", source: "board", text: "hỏi", deliver: false, conversation: "ops" });
	const row = writer.get("m2");
	assert.ok(row);
	const original = Spool.prototype.abandon;
	Spool.prototype.abandon = function (key: string) {
		writer.finish(row.seq, "done", "kịp");
		return original.call(this, key);
	};
	try {
		const exit = await runSubmit(["--key", "m2", "--source", "board", "--wait"], "hỏi", env(home));
		assert.equal(exit.code, 0);
		assert.equal(exit.stdout, "kịp\n");
		assert.deepEqual(writer.latePending(5), []);
	} finally {
		Spool.prototype.abandon = original;
		writer.close();
	}
});

test("a main row that times out is not marked abandoned", async () => {
	const home = tempHome();
	const exit = await runSubmit(["--key", "m3", "--source", "main", "--wait"], "hỏi", env(home));
	assert.equal(exit.code, 1);
	assert.equal(withSpool(home, (spool) => spool.abandon("m3")), true);
});
