import assert from "node:assert/strict";
import { test } from "node:test";
import { inboundRow, splitParts } from "../src/telegram.ts";

const update = (id: number, chat: number, text?: string) => ({
	update_id: id,
	message: { chat: { id: chat }, ...(text === undefined ? {} : { text }) },
});

test("an owner text update becomes a delivered owner row keyed by update id", () => {
	assert.deepEqual(inboundRow(update(7, 42, "xin chào"), "42"), {
		key: "tg-7",
		source: "telegram",
		text: "xin chào",
		deliver: true,
		conversation: "owner",
	});
});

test("an update from another chat is ignored", () => {
	assert.equal(inboundRow(update(8, 99, "hi"), "42"), undefined);
});

test("an update with no text is skipped", () => {
	assert.equal(inboundRow(update(9, 42), "42"), undefined);
	assert.equal(inboundRow({ update_id: 10 }, "42"), undefined);
	assert.equal(inboundRow(update(11, 42, ""), "42"), undefined);
});

test("a 10000 character answer splits into three parts that rejoin exactly", () => {
	const text = "a".repeat(10000);
	const parts = splitParts(text);
	assert.deepEqual(parts.map((part) => part.length), [4096, 4096, 1808]);
	assert.equal(parts.join(""), text);
});

test("a split never cuts a surrogate pair", () => {
	const text = "a".repeat(4095) + "😀" + "b";
	const parts = splitParts(text);
	assert.equal(parts.join(""), text);
	for (const part of parts) assert.ok(!/[\ud800-\udbff]$/.test(part));
});

test("an empty answer has no parts", () => {
	assert.deepEqual(splitParts(""), []);
});
