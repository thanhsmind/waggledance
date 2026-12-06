import assert from "node:assert/strict";
import { existsSync, mkdtempSync, readdirSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { Memory, MemoryRefused } from "../../src/memory.ts";
import { Spool } from "../../src/spool.ts";
import { createMemoryTools } from "../../src/tools/memory.ts";

const NOW = new Date(2026, 11, 6, 12, 0).getTime();

function open() {
	const home = mkdtempSync(join(tmpdir(), "wd-mem-"));
	const spool = Spool.open(join(home, "spool.db"));
	return { home, spool, memory: new Memory(home, spool) };
}

const input = (name: string, over: Record<string, string> = {}) => ({ name, description: "d", body: "b", source: "wd", ...over });

test("a saved memory survives reopening and appears in the index", () => {
	const { home, spool, memory } = open();
	memory.save(input("alpha", { description: "owner of alpha is An" }), NOW);
	const again = new Memory(home, spool);
	assert.match(again.renderIndex(NOW), /- alpha: owner of alpha is An \[wd\]/);
});

test("bad names are refused before any file is touched", () => {
	const { home, memory } = open();
	for (const name of ["../x", "a/b", "Abc", "", "-a"]) assert.throws(() => memory.save(input(name), NOW), MemoryRefused);
	assert.deepEqual(readdirSync(join(home, "memory")), []);
});

test("secret-looking text is refused without echo, hashes slugs and drive links pass", () => {
	const { home, memory } = open();
	const secret = "aB3dE5gH7jK9mN1pQ3sT5vW7yZ9bD1fG3";
	for (const body of [`key ${secret}`, "ghp_abcdef", "use Bearer abc", "sk-live"]) {
		assert.throws(
			() => memory.save(input("s", { body }), NOW),
			(error: Error) => error instanceof MemoryRefused && !error.message.includes(body.split(" ").pop() as string),
		);
	}
	assert.deepEqual(readdirSync(join(home, "memory")), []);
	memory.save(input("ok", { body: `${"a1b2c3d4e5".repeat(4)} ${"my-long-kebab-slug-".repeat(2)}end https://drive.google.com/file/d/${secret}/view` }), NOW);
	assert.ok(memory.read("ok"));
});

test("expired lines hide while the file stays, and renders are byte-identical", () => {
	const { home, memory } = open();
	memory.save(input("old", { expires: "2026-12-05" }), NOW);
	memory.save(input("new"), NOW);
	const first = memory.renderIndex(NOW);
	assert.doesNotMatch(first, /- old:/);
	assert.match(first, /1 expired/);
	assert.ok(existsSync(join(home, "memory", "old.md")));
	assert.equal(memory.renderIndex(NOW), first);
});

test("the index is capped with a notice and old entries show their age", () => {
	const { memory } = open();
	for (let i = 0; i < 250; i++) memory.save(input(`m${i}`), NOW - 3 * 86_400_000);
	const lines = memory.renderIndex(NOW).split("\n");
	assert.equal(lines.length, 202);
	assert.match(lines.at(-1) as string, /^\(\d+ more/);
	assert.match(lines[1] as string, /\(3 days old\)$/);
});

test("changes count saves and forgets, and reset clears", () => {
	const { memory } = open();
	memory.save(input("a"), NOW);
	memory.save(input("a"), NOW, false);
	assert.equal(memory.forget("a"), true);
	assert.equal(memory.forget("a"), false);
	assert.equal(memory.changes(), 2);
	memory.resetChanges();
	assert.equal(memory.changes(), 0);
});

test("unparseable files land in problems", () => {
	const { home, memory } = open();
	writeFileSync(join(home, "memory", "broken.md"), "no frontmatter");
	assert.deepEqual(memory.list().problems, ["broken"]);
});

test("source owner needs a running telegram row, and a tidy row leaves the counter", async () => {
	const { memory } = open();
	let running: { source: string; key: string } | undefined = { source: "board", key: "b-1" };
	const tools = createMemoryTools({ store: memory, runningOf: () => running });
	const save = tools.find((tool) => tool.name === "memory_save");
	assert.ok(save);
	const run = (args: object) => (save as unknown as { execute(a: object, api: object): Promise<{ isError: boolean }> }).execute(args, { conversationId: 1, callId: "c" });
	assert.equal((await run(input("o", { source: "owner" }))).isError, true);
	assert.equal(memory.read("o"), undefined);
	running = { source: "telegram", key: "tg-1" };
	assert.equal((await run(input("o", { source: "owner" }))).isError, false);
	assert.equal(memory.changes(), 1);
	running = { source: "schedule", key: "routine-memory-tidy-99" };
	await run(input("t"));
	assert.equal(memory.changes(), 1);
	running = { source: "schedule", key: "routine-memory-tidy-weekly-99" };
	await run(input("w"));
	assert.equal(memory.changes(), 2);
});
