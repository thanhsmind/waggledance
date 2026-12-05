export type Parsed<T> = { readonly ok: true; readonly value: T } | { readonly ok: false; readonly error: string };

export type Cron = {
	readonly minute: ReadonlySet<number>;
	readonly hour: ReadonlySet<number>;
	readonly day: ReadonlySet<number>;
	readonly month: ReadonlySet<number>;
	readonly weekday: ReadonlySet<number>;
	readonly dayRestricted: boolean;
	readonly weekdayRestricted: boolean;
};

const UNIT_MS = { s: 1000, m: 60_000, h: 3_600_000, d: 86_400_000 } as const;
const DURATION = /^([1-9][0-9]*)([smhd])$/;
const MINUTE_MS = 60_000;
const SEARCH_YEARS = 5;

export function parseDuration(text: string): number | undefined {
	const match = DURATION.exec(text.trim());
	if (match === null) return undefined;
	const ms = Number(match[1]) * UNIT_MS[match[2] as keyof typeof UNIT_MS];
	return Number.isSafeInteger(ms) ? ms : undefined;
}

type Field = { readonly name: string; readonly min: number; readonly max: number };

const FIELDS: readonly Field[] = [
	{ name: "minute", min: 0, max: 59 },
	{ name: "hour", min: 0, max: 23 },
	{ name: "day-of-month", min: 1, max: 31 },
	{ name: "month", min: 1, max: 12 },
	{ name: "day-of-week", min: 0, max: 7 },
];

function parseNumber(text: string, field: Field): Parsed<number> {
	if (!/^[0-9]+$/.test(text)) return { ok: false, error: `${field.name}: ${JSON.stringify(text)} is not a number` };
	const value = Number(text);
	if (value < field.min || value > field.max) {
		return { ok: false, error: `${field.name}: ${value} is out of range ${field.min}-${field.max}` };
	}
	return { ok: true, value };
}

function parseField(text: string, field: Field): Parsed<Set<number>> {
	const values = new Set<number>();
	for (const part of text.split(",")) {
		const [range = "", step, ...extra] = part.split("/");
		if (extra.length > 0) return { ok: false, error: `${field.name}: bad part ${JSON.stringify(part)}` };
		let from: number;
		let to: number;
		if (range === "*") {
			from = field.min;
			to = field.name === "day-of-week" ? 6 : field.max;
		} else {
			const [low = "", high, ...more] = range.split("-");
			if (more.length > 0) return { ok: false, error: `${field.name}: bad part ${JSON.stringify(part)}` };
			const start = parseNumber(low, field);
			if (!start.ok) return start;
			from = start.value;
			to = from;
			if (high !== undefined) {
				const end = parseNumber(high, field);
				if (!end.ok) return end;
				to = end.value;
				if (to < from) return { ok: false, error: `${field.name}: range ${range} runs backwards` };
			} else if (step !== undefined) {
				return { ok: false, error: `${field.name}: a step needs * or a range, got ${JSON.stringify(part)}` };
			}
		}
		let stride = 1;
		if (step !== undefined) {
			if (!/^[0-9]+$/.test(step) || Number(step) < 1) {
				return { ok: false, error: `${field.name}: step ${JSON.stringify(step)} must be a positive number` };
			}
			stride = Number(step);
		}
		for (let value = from; value <= to; value += stride) values.add(field.name === "day-of-week" && value === 7 ? 0 : value);
	}
	return { ok: true, value: values };
}

export function parseCron(text: string): Parsed<Cron> {
	const parts = text.trim().split(/\s+/);
	if (parts.length !== FIELDS.length) {
		return { ok: false, error: `a cron expression has ${FIELDS.length} fields: minute hour day-of-month month day-of-week` };
	}
	const sets: Set<number>[] = [];
	for (const [index, field] of FIELDS.entries()) {
		const parsed = parseField(parts[index] ?? "", field);
		if (!parsed.ok) return parsed;
		sets.push(parsed.value);
	}
	const [minute, hour, day, month, weekday] = sets as [Set<number>, Set<number>, Set<number>, Set<number>, Set<number>];
	return {
		ok: true,
		value: {
			minute,
			hour,
			day,
			month,
			weekday,
			dayRestricted: !(parts[2] ?? "").startsWith("*"),
			weekdayRestricted: !(parts[4] ?? "").startsWith("*"),
		},
	};
}

function dayMatches(cron: Cron, date: Date): boolean {
	const byDay = cron.day.has(date.getDate());
	const byWeekday = cron.weekday.has(date.getDay());
	if (cron.dayRestricted && cron.weekdayRestricted) return byDay || byWeekday;
	return byDay && byWeekday;
}

export function nextAfter(cron: Cron, after: number): number | undefined {
	const limit = after + SEARCH_YEARS * 366 * 86_400_000;
	let at = Math.floor(after / MINUTE_MS) * MINUTE_MS + MINUTE_MS;
	while (at <= limit) {
		const date = new Date(at);
		if (!cron.month.has(date.getMonth() + 1)) {
			at = new Date(date.getFullYear(), date.getMonth() + 1, 1).getTime();
		} else if (!dayMatches(cron, date)) {
			at = new Date(date.getFullYear(), date.getMonth(), date.getDate() + 1).getTime();
		} else if (!cron.hour.has(date.getHours())) {
			at += (60 - date.getMinutes()) * MINUTE_MS;
		} else if (!cron.minute.has(date.getMinutes())) {
			at += MINUTE_MS;
		} else {
			return at;
		}
	}
	return undefined;
}

export function nextEvery(createdAt: number, everyMs: number, after: number): number {
	const steps = Math.max(0, Math.floor((after - createdAt) / everyMs)) + 1;
	return createdAt + steps * everyMs;
}
