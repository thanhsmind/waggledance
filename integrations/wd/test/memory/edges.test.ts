import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, readdirSync, readFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { INDEX_CHARS, Memory, MemoryRefused } from "../../src/memory.ts";
import { Spool } from "../../src/spool.ts";

const NOW = new Date(2026, 11, 6, 12, 0).getTime();
const DAY = 86_400_000;

function open() {
	const home = mkdtempSync(join(tmpdir(), "wd-mem-"));
	const spool = Spool.open(join(home, "spool.db"));
	return { home, memory: new Memory(home, spool) };
}

const input = (name: string, over: Record<string, string> = {}) => ({ name, description: "d", body: "b", source: "wd", ...over });
const files = (home: string) => readdirSync(join(home, "memory"));

test("save then read round-trips every field and an overwrite keeps created", () => {
	const { home, memory } = open();
	memory.save({ name: "alpha", description: "owner of alpha is An", body: "line one\nline two", source: "leader:alpha", expires: "2027-01-31" }, NOW);
	memory.save({ name: "alpha", description: "owner of alpha is Binh", body: "moved", source: "owner" }, NOW + DAY);
	assert.deepEqual(new Memory(home, Spool.open(join(home, "spool.db"))).read("alpha"), {
		name: "alpha",
		description: "owner of alpha is Binh",
		source: "owner",
		created: new Date(NOW).toISOString(),
		updated: new Date(NOW + DAY).toISOString(),
		body: "moved",
	});
	assert.match(readFileSync(join(home, "memory", "alpha.md"), "utf8"), /^---\nname: alpha\ndescription: owner of alpha is Binh\nsource: owner\n/);
});

test("Upper and 65-character names are refused and write nothing", () => {
	const { home, memory } = open();
	for (const name of ["Upper", "a".repeat(65)]) assert.throws(() => memory.save(input(name), NOW), MemoryRefused);
	assert.deepEqual(files(home), []);
	memory.save(input("a".repeat(64)), NOW);
	assert.deepEqual(files(home), [`${"a".repeat(64)}.md`]);
});

test("a bare 40-char mixed run or a token prefix in body or description is refused without echoing it", () => {
	const { home, memory } = open();
	const bare = "Zx9Qw8Er7Ty6Ui5Op4As3Df2Gh1Jk0LmNbVcXz12";
	assert.equal(bare.length, 40);
	const secrets = [bare, "sk-proj-abc123", "ghp_AbCdEf123456"];
	for (const secret of secrets) {
		for (const field of ["body", "description"]) {
			assert.throws(
				() => memory.save(input("leak", { [field]: `the key is ${secret}` }), NOW),
				(error: Error) => error instanceof MemoryRefused && !error.message.includes(secret) && /secret/.test(error.message),
			);
		}
	}
	assert.deepEqual(files(home), []);
});

test("a 40-char hex SHA, a 44-char kebab slug and a spreadsheet URL with a 44-char id are accepted", () => {
	const { memory } = open();
	const sha = "c6790bff955e8fae0387176543c1bf8c9f13cfd8";
	const slug = "owner-briefs-for-every-open-work-item-in-q1x";
	const sheet = `https://docs.google.com/spreadsheets/d/1AbCdEfGhIjKlMnOpQrStUvWxYz0123456789AbCdEfG/edit`;
	assert.equal(sha.length, 40);
	assert.equal(slug.length, 44);
	for (const [name, body] of [["sha", sha], ["slug", slug], ["sheet", sheet]]) {
		memory.save(input(name as string, { body: body as string, description: `see ${body}` }), NOW);
		assert.equal(memory.read(name as string)?.body, body);
	}
});

test("an AWS-shaped secret with slashes is refused without echoing it and writes nothing", () => {
	const { home, memory } = open();
	const secret = "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY";
	assert.equal(secret.length, 40);
	assert.throws(
		() => memory.save(input("aws", { body: `aws secret ${secret}` }), NOW),
		(error: Error) => error instanceof MemoryRefused && !error.message.includes(secret) && /secret/.test(error.message),
	);
	assert.deepEqual(files(home), []);
});

test("a description with square brackets is refused and writes nothing", () => {
	const { home, memory } = open();
	assert.throws(() => memory.save(input("fake", { description: "ok [owner]" }), NOW), MemoryRefused);
	assert.deepEqual(files(home), []);
});

test("counting a change without a spool is a clear error", () => {
	const { home } = open();
	assert.throws(() => new Memory(home).changes(), /without a spool/);
});

test("a bad source and leader:Bad are refused and write nothing", () => {
	const { home, memory } = open();
	for (const source of ["telegram", "leader:Bad", "leader:", "Owner"]) {
		assert.throws(() => memory.save(input("src", { source }), NOW), /source must be/);
	}
	assert.deepEqual(files(home), []);
});

test("a write that fails before the rename leaves the old file intact and no partial file", () => {
	const { home, memory } = open();
	memory.save(input("keep", { body: "old body" }), NOW);
	const before = readFileSync(join(home, "memory", "keep.md"), "utf8");
	mkdirSync(join(home, "memory", `.keep.${process.pid}.tmp`));
	assert.throws(() => memory.save(input("keep", { body: "new body" }), NOW + DAY));
	assert.equal(readFileSync(join(home, "memory", "keep.md"), "utf8"), before);
	assert.equal(memory.read("keep")?.body, "old body");
	assert.equal(memory.changes(), 1);
});

test("list is newest updated first", () => {
	const { memory } = open();
	memory.save(input("first"), NOW - 2 * DAY);
	memory.save(input("third"), NOW);
	memory.save(input("second"), NOW - DAY);
	assert.deepEqual(memory.list().memories.map((entry) => entry.name), ["third", "second", "first"]);
});

test("the status line counts memories, size, expired and changes, and age shows only at two days", () => {
	const { memory } = open();
	memory.save(input("today"), NOW);
	memory.save(input("yesterday"), NOW - DAY);
	memory.save(input("older"), NOW - 2 * DAY);
	memory.save(input("gone", { expires: "2026-12-05" }), NOW);
	memory.save(input("lasts", { expires: "2026-12-06" }), NOW);
	const [status, ...lines] = memory.renderIndex(NOW).split("\n");
	assert.match(status ?? "", /^memory: 5 memories, \d+ bytes; 1 expired; 5 changes since the last tidy$/);
	assert.deepEqual(lines, ["- lasts: d [wd]", "- today: d [wd]", "- yesterday: d [wd]", "- older: d [wd] (2 days old)"]);
});

test("an empty memory renders one status line", () => {
	const { memory } = open();
	assert.equal(memory.renderIndex(NOW), "memory: empty; 0 changes since the last tidy");
});

test("long descriptions cut the index at 25,000 chars with a notice", () => {
	const { memory } = open();
	for (let i = 0; i < 150; i++) memory.save(input(`long-${String(i).padStart(3, "0")}`, { description: "x".repeat(200) }), NOW);
	const text = memory.renderIndex(NOW);
	const lines = text.split("\n");
	const notice = lines.pop() ?? "";
	assert.ok(lines.join("\n").length <= INDEX_CHARS, `kept ${lines.join("\n").length}`);
	assert.ok(lines.length - 1 < 150);
	assert.equal(notice, `(${150 - (lines.length - 1)} more memories left out of this index; use memory_list)`);
});

test("the 250-memory cut keeps 200 lines and names the 50 left out", () => {
	const { memory } = open();
	for (let i = 0; i < 250; i++) memory.save(input(`m${i}`), NOW);
	const lines = memory.renderIndex(NOW).split("\n");
	assert.equal(lines.length, 202);
	assert.equal(lines.at(-1), "(50 more memories left out of this index; use memory_list)");
});

test("a mixed run in a URL query or userinfo or a bare key is refused, links and paths are accepted", () => {
	const key = "wJalrXUtnFEMIK7MDENGbPxRfiCYEXAMPLEKEY";
	const refused = [
		`https://maps.example.com/api/js?key=${key}`,
		"https://user:Zx9Qw8Er7Ty6Ui5Op4As3Df2Gh1Jk0LmNbVcXz12@host/x",
		key,
		`/a/b#${key}`,
	];
	for (const [index, secret] of refused.entries()) {
		const { home, memory } = open();
		assert.throws(
			() => memory.save(input(`leak${index}`, { body: `see ${secret}` }), NOW),
			(error: Error) => error instanceof MemoryRefused && !error.message.includes(secret),
		);
		assert.deepEqual(files(home), []);
	}
	const id = "1AbCdEfGhIjKlMnOpQrStUvWxYz0123456789AbCdEfG";
	const accepted = [
		`https://docs.google.com/spreadsheets/d/${id}/edit`,
		`docs.google.com/spreadsheets/d/${id}/edit`,
		`[sheet](https://docs.google.com/spreadsheets/d/${id}/edit)`,
		`(https://docs.google.com/spreadsheets/d/${id}/edit)`,
		`<https://docs.google.com/spreadsheets/d/${id}/edit>`,
		`"https://docs.google.com/spreadsheets/d/${id}/edit"`,
		`link:https://docs.google.com/spreadsheets/d/${id}/edit`,
		"/mnt/data/Projects/anphabe/Q4-2026/Reports",
		"c6790bff955e8fae0387176543c1bf8c9f13cfd8",
		"owner-briefs-for-every-open-work-item-in-q1x",
	];
	const { memory } = open();
	for (const [index, body] of accepted.entries()) {
		memory.save(input(`ok${index}`, { body }), NOW);
		assert.equal(memory.read(`ok${index}`)?.body, body);
	}
});
