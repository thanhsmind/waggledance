import assert from "node:assert/strict";
import { test } from "node:test";
import { type Cron, nextAfter, nextEvery, parseCron, parseDuration } from "../../src/cron.ts";

const at = (year: number, month: number, day: number, hour = 0, minute = 0) => new Date(year, month - 1, day, hour, minute).getTime();
const HOUR = 3_600_000;

function cron(text: string): Cron {
	const parsed = parseCron(text);
	assert.ok(parsed.ok, `${text} parses`);
	return parsed.value;
}

test("parseDuration reads the Pots forms and refuses junk", () => {
	assert.equal(parseDuration("90s"), 90_000);
	assert.equal(parseDuration("30m"), 1_800_000);
	assert.equal(parseDuration("2h"), 2 * HOUR);
	assert.equal(parseDuration("1d"), 24 * HOUR);
	assert.equal(parseDuration(" 5m "), 300_000);
	for (const junk of ["", "0m", "5", "m", "1.5h", "-1h", "1w", "2 h", "1h30m", "01h"]) {
		assert.equal(parseDuration(junk), undefined, JSON.stringify(junk));
	}
});

test("parseCron accepts stars, lists, ranges and steps", () => {
	const look = cron("0 8-20/3 * * *");
	assert.deepEqual([...look.minute], [0]);
	assert.deepEqual([...look.hour], [8, 11, 14, 17, 20]);
	assert.equal(look.day.size, 31);
	assert.equal(look.dayRestricted, false);
	assert.equal(look.weekdayRestricted, false);
	assert.deepEqual([...cron("*/15 * * * *").minute], [0, 15, 30, 45]);
	assert.deepEqual([...cron("0 9 * * 1,3,5").weekday], [1, 3, 5]);
	assert.deepEqual([...cron("0 9 * * 7").weekday], [0]);
	assert.deepEqual([...cron("0 9 1-10/4 * *").day], [1, 5, 9]);
	assert.equal(cron("0 9 1 * 1").dayRestricted, true);
});

test("parseCron refuses junk and names the field at fault", () => {
	const cases: [string, RegExp][] = [
		["* * * *", /5 fields/],
		["* * * * * *", /5 fields/],
		["60 * * * *", /^minute: 60 is out of range 0-59/],
		["0 24 * * *", /^hour: 24 is out of range/],
		["0 0 0 * *", /^day-of-month: 0 is out of range 1-31/],
		["0 0 * 13 *", /^month: 13 is out of range 1-12/],
		["0 0 * * 8", /^day-of-week: 8 is out of range 0-7/],
		["x * * * *", /^minute: "x" is not a number/],
		["0 5-2 * * *", /^hour: range 5-2 runs backwards/],
		["*/0 * * * *", /^minute: step "0" must be a positive number/],
		["0 5/2 * * *", /^hour: a step needs \* or a range/],
		["0 1-2-3 * * *", /^hour: bad part/],
		["0 0 * JAN *", /^month: "JAN" is not a number/],
	];
	for (const [text, error] of cases) {
		const parsed = parseCron(text);
		assert.equal(parsed.ok, false, text);
		if (!parsed.ok) assert.match(parsed.error, error, text);
	}
});

test("nextAfter on the 31st skips the months that have none", () => {
	const thirtyFirst = cron("0 9 31 * *");
	assert.equal(nextAfter(thirtyFirst, at(2027, 1, 31, 9)), at(2027, 3, 31, 9));
	assert.equal(nextAfter(thirtyFirst, at(2027, 3, 31, 10)), at(2027, 5, 31, 9));
	assert.equal(nextAfter(thirtyFirst, at(2027, 12, 31, 9)), at(2028, 1, 31, 9));
});

test("nextAfter on Feb 29 waits for the next leap year", () => {
	const leapDay = cron("0 12 29 2 *");
	assert.equal(nextAfter(leapDay, at(2027, 1, 1)), at(2028, 2, 29, 12));
	assert.equal(nextAfter(leapDay, at(2028, 2, 29, 12)), at(2032, 2, 29, 12));
	assert.equal(nextAfter(cron("0 0 * 2 *"), at(2027, 2, 28, 0)), at(2028, 2, 1, 0));
	assert.equal(nextAfter(cron("0 0 * 2 *"), at(2028, 2, 28, 0)), at(2028, 2, 29, 0));
});

test("nextAfter walks step and list fields within and across days", () => {
	const look = cron("0 8-20/3 * * *");
	assert.equal(nextAfter(look, at(2027, 6, 1, 7, 59)), at(2027, 6, 1, 8));
	assert.equal(nextAfter(look, at(2027, 6, 1, 8)), at(2027, 6, 1, 11));
	assert.equal(nextAfter(look, at(2027, 6, 1, 12, 30)), at(2027, 6, 1, 14));
	assert.equal(nextAfter(look, at(2027, 6, 1, 20)), at(2027, 6, 2, 8));
	const quarter = cron("*/15 * * * *");
	assert.equal(nextAfter(quarter, at(2027, 6, 1, 23, 50)), at(2027, 6, 2, 0, 0));
	const listed = cron("5,35 1,13 * * *");
	assert.equal(nextAfter(listed, at(2027, 6, 1, 1, 5)), at(2027, 6, 1, 1, 35));
	assert.equal(nextAfter(listed, at(2027, 6, 1, 1, 35)), at(2027, 6, 1, 13, 5));
	assert.equal(nextAfter(listed, at(2027, 6, 1, 13, 35)), at(2027, 6, 2, 1, 5));
});

test("nextAfter takes day-of-month OR day-of-week when both are restricted, AND when one is a star", () => {
	const either = cron("0 9 15 * 1");
	assert.equal(nextAfter(either, at(2027, 6, 1, 10)), at(2027, 6, 7, 9));
	assert.equal(nextAfter(either, at(2027, 6, 14, 10)), at(2027, 6, 15, 9));
	assert.equal(nextAfter(either, at(2027, 6, 15, 10)), at(2027, 6, 21, 9));
	assert.equal(nextAfter(cron("0 9 * * 1"), at(2027, 6, 14, 10)), at(2027, 6, 21, 9));
	assert.equal(nextAfter(cron("0 9 15 * *"), at(2027, 6, 1, 10)), at(2027, 6, 15, 9));
	assert.equal(nextAfter(cron("0 9 */10 * 1"), at(2027, 6, 1, 10)), at(2027, 6, 21, 9));
});

test("nextAfter gives up on a date that never comes", () => {
	assert.equal(nextAfter(cron("0 0 31 2 *"), at(2027, 1, 1)), undefined);
});

test("an every-schedule's next time sits on its created_at grid", () => {
	const created = at(2027, 6, 1, 8);
	assert.equal(nextEvery(created, 2 * HOUR, at(2027, 6, 1, 13, 30)), at(2027, 6, 1, 14));
	assert.equal(nextEvery(created, 2 * HOUR, at(2027, 6, 1, 14)), at(2027, 6, 1, 16));
	assert.equal(nextEvery(created, 2 * HOUR, created), at(2027, 6, 1, 10));
	assert.equal(nextEvery(created, 2 * HOUR, created - HOUR), at(2027, 6, 1, 10));
});
