import { createHash } from "node:crypto";
import { defineTool, type ToolRegistration } from "@earendil-works/pi-durable";
import { bool, int, obj, oneOf, opt, str } from "@earendil-works/pi-schema";
import { parseDuration, type Parsed } from "../cron.ts";
import { localTime } from "../outage.ts";
import type { Routine, Schedule, Wake } from "../schedule.ts";
import type { Conversation } from "../spool.ts";

export type ScheduleDeps = {
	readonly store: Schedule;
	readonly laneOf: (conversationId: number) => Conversation;
};

const LOCAL_TIME = /^(\d{4})-(\d{2})-(\d{2})[ T](\d{2}):(\d{2})$/;
const LANES = ["owner", "ops"] as const;

export function wakeRequestId(callId: string): string {
	return `call-${createHash("sha256").update(callId).digest("hex").slice(0, 16)}`;
}

export function parseLocalTime(text: string): number | undefined {
	const match = LOCAL_TIME.exec(text.trim());
	if (match === null) return undefined;
	const [year, month, day, hour, minute] = match.slice(1).map(Number) as [number, number, number, number, number];
	const date = new Date(year, month - 1, day, hour, minute);
	const exact = date.getFullYear() === year && date.getMonth() === month - 1 && date.getDate() === day && date.getHours() === hour;
	return exact ? date.getTime() : undefined;
}

export function whenOf(input: { readonly at?: string | undefined; readonly in?: string | undefined }, now: number): Parsed<number> {
	const at = input.at?.trim() ?? "";
	const wait = input.in?.trim() ?? "";
	if ((at === "") === (wait === "")) return { ok: false, error: "give exactly one of at and in" };
	if (at !== "") {
		const time = parseLocalTime(at);
		if (time === undefined) return { ok: false, error: `bad at ${JSON.stringify(at)}: use a local date and time like 2026-12-07 08:00` };
		if (time <= now) return { ok: false, error: `at ${JSON.stringify(at)} is not in the future` };
		return { ok: true, value: time };
	}
	const ms = parseDuration(wait);
	if (ms === undefined) return { ok: false, error: `bad in ${JSON.stringify(wait)}: use a number and s, m, h or d, like 90s, 30m, 2h or 1d` };
	return { ok: true, value: now + ms };
}

export function everyOf(text: string): Parsed<number> {
	const ms = parseDuration(text);
	if (ms === undefined) return { ok: false, error: `bad every ${JSON.stringify(text)}: use a number and s, m, h or d, like 90s, 30m, 2h or 1d` };
	return { ok: true, value: ms };
}

export function wakeView(wake: Wake, now: number) {
	return {
		id: wake.id,
		due: localTime(wake.dueAt, now),
		dueAt: wake.dueAt,
		conversation: wake.conversation,
		setBy: wake.setBy,
		note: wake.note,
	};
}

export function routineView(routine: Routine, now: number) {
	return {
		name: routine.name,
		...(routine.everyMs === null ? { cron: routine.cron } : { everyMs: routine.everyMs }),
		conversation: routine.conversation,
		...(routine.child ? { child: true } : {}),
		next: localTime(routine.nextAt, now),
		nextAt: routine.nextAt,
		note: routine.note,
	};
}

function reply(value: unknown, isError = false) {
	return { output: [{ type: "text" as const, text: typeof value === "string" ? value : JSON.stringify(value) }], isError };
}

function refused(text: string) {
	return reply(text, true);
}

function present(value: string | undefined): value is string {
	return value !== undefined && value.trim() !== "";
}

const UNCONFIGURED = "the schedule is not configured";

export function createScheduleTools(schedule: ScheduleDeps | undefined): ToolRegistration[] {
	const guarded = <A>(run: (deps: ScheduleDeps, args: A, callId: string, conversationId: number) => unknown) =>
		async (args: A, api: { readonly callId: string; readonly conversationId: unknown }) =>
			schedule === undefined ? refused(UNCONFIGURED) : run(schedule, args, api.callId, Number(api.conversationId));

	return [
		defineTool({
			name: "wake_set",
			description:
				"Wake yourself once later with a note. Give exactly one of at (a local date and time like 2026-12-07 08:00, in the future) or in (a duration like 90s, 30m, 2h, 1d). Set for_owner true when the owner asked for this reminder or timed task. conversation is owner or ops and defaults to the conversation you are in; an owner conversation answer goes to the owner. Calling it twice for the same tool call does not add a second wake. The reply states the wake's id and its due time in local time.",
			parameters: obj({ note: str(), for_owner: opt(bool()), at: opt(str()), in: opt(str()), conversation: opt(oneOf(LANES)) }),
			replay: "safe",
			execute: guarded((deps, args, callId, conversationId) => {
				if (!present(args.note)) return refused("wake_set needs a note.");
				const now = Date.now();
				const when = whenOf(args, now);
				if (!when.ok) return refused(when.error);
				const wake = deps.store.addWake(
					{
						dueAt: when.value,
						note: args.note,
						conversation: args.conversation ?? deps.laneOf(conversationId),
						setBy: args.for_owner === true ? "owner" : "wd",
						requestId: wakeRequestId(callId),
					},
					now,
				);
				return reply(wakeView(wake, now));
			}),
		}),
		defineTool({
			name: "wake_list",
			description: "List the wakes still waiting, soonest first, each with its id and due time in local time.",
			parameters: obj({}),
			replay: "safe",
			execute: guarded((deps) => {
				const now = Date.now();
				return reply(deps.store.listWakes().map((wake) => wakeView(wake, now)));
			}),
		}),
		defineTool({
			name: "wake_cancel",
			description: "Cancel a waiting wake by its id. A wake that already fired cannot be cancelled.",
			parameters: obj({ id: int() }),
			replay: "safe",
			execute: guarded((deps, args: { id: number }) => {
				if (deps.store.cancelWake(args.id) || deps.store.listWakes("cancelled").some((wake) => wake.id === args.id)) {
					return reply({ id: args.id, cancelled: true });
				}
				return refused(`no waiting wake ${args.id}: it already fired, was cancelled or never existed.`);
			}),
		}),
		defineTool({
			name: "routine_set",
			description:
				"Create or replace a named routine that wakes you again and again with a note. Give exactly one of every (a duration like 30m, 2h, 1d) or cron (five fields, minute hour day-of-month month day-of-week, in local time). conversation is owner or ops and defaults to owner. Set child true to start a background child at each time with the note as its brief, reporting into that conversation, instead of waking you with the note; it is skipped while its previous child still works. Setting a name that exists replaces that routine. The reply states the routine's next time in local time.",
			parameters: obj({ name: str(), note: str(), every: opt(str()), cron: opt(str()), conversation: opt(oneOf(LANES)), child: opt(bool()) }),
			replay: "safe",
			execute: guarded((deps, args) => {
				if (!present(args.note)) return refused("routine_set needs a note.");
				const now = Date.now();
				const every = present(args.every) ? everyOf(args.every) : undefined;
				if (every !== undefined && !every.ok) return refused(every.error);
				const set = deps.store.setRoutine(
					{
						name: args.name,
						note: args.note,
						conversation: args.conversation ?? "owner",
						...(args.child === true ? { child: true } : {}),
						...(every === undefined ? {} : { everyMs: every.value }),
						...(present(args.cron) ? { cron: args.cron } : {}),
					},
					now,
				);
				return set.ok ? reply(routineView(set.value, now)) : refused(set.error);
			}),
		}),
		defineTool({
			name: "routine_list",
			description: "List the routines, each with its schedule and next time in local time.",
			parameters: obj({}),
			replay: "safe",
			execute: guarded((deps) => {
				const now = Date.now();
				return reply(deps.store.listRoutines().map((routine) => routineView(routine, now)));
			}),
		}),
		defineTool({
			name: "routine_remove",
			description: "Remove a routine by name. Removing look turns the default check-in off for good.",
			parameters: obj({ name: str() }),
			replay: "safe",
			execute: guarded((deps, args: { name: string }) =>
				deps.store.removeRoutine(args.name) ? reply({ name: args.name, removed: true }) : refused(`no routine named ${JSON.stringify(args.name)}.`),
			),
		}),
	];
}
