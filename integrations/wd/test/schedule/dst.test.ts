process.env.TZ = "Europe/Berlin";

import assert from "node:assert/strict";
import { test } from "node:test";
import { nextAfter, parseCron } from "../../src/cron.ts";

test("a daily cron keeps its local hour across the spring DST change in Europe/Berlin", () => {
	const parsed = parseCron("0 8 * * *");
	assert.ok(parsed.ok);
	const saturday = Date.parse("2027-03-27T07:00:00Z");
	assert.equal(new Date(saturday).getHours(), 8);
	const sunday = nextAfter(parsed.value, saturday);
	assert.equal(sunday, Date.parse("2027-03-28T06:00:00Z"));
	assert.equal(new Date(sunday ?? 0).getHours(), 8);
	assert.equal((sunday ?? 0) - saturday, 23 * 3_600_000);
});
