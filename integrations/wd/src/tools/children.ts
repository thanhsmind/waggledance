import { createHash } from "node:crypto";
import { defineTool, type ToolRegistration } from "@earendil-works/pi-durable";
import { int, obj, oneOf, opt, str } from "@earendil-works/pi-schema";
import { type Child, childLane, type Children } from "../children.ts";
import { localTime } from "../outage.ts";
import type { Lane } from "../spool.ts";

export type ChildrenDeps = {
	readonly store: Children;
	readonly laneOf: (conversationId: number) => Lane;
};

const ACTIONS = ["start", "list", "result", "message", "stop"] as const;
const HEAD = 120;

function reply(value: unknown, isError = false) {
	return { output: [{ type: "text" as const, text: typeof value === "string" ? value : JSON.stringify(value) }], isError };
}

function head(text: string | null): string | null {
	return text === null || text.length <= HEAD ? text : `${text.slice(0, HEAD)}…`;
}

function view(child: Child, now: number) {
	return {
		id: child.id,
		status: child.status,
		parent: child.parent,
		started: localTime(child.startedAt, now),
		brief: head(child.brief),
		answer: head(child.answer),
	};
}

function present(value: string | undefined): value is string {
	return value !== undefined && value.trim() !== "";
}

export function createChildrenTools(deps: ChildrenDeps | undefined): ToolRegistration[] {
	if (deps === undefined) return [];
	const { store } = deps;
	return [
		defineTool({
			name: "task",
			description:
				"Run reading work in the background with children. action start gives brief, a self-contained text a helper reads with no other context; the reply states the child's id. The child reads projects, runs and the board, never writes, and reports back to you as a [con <n> xong] message. Starting twice for the same tool call does not start a second child; at most 5 work at once. list shows every child with its status. result needs id and gives the status and the last answer in full. message needs id and text and reaches a working child. stop needs id and stops a working child.",
			parameters: obj({ action: oneOf(ACTIONS), brief: opt(str()), id: opt(int()), text: opt(str()) }),
			replay: "safe",
			execute: async (args, api) => {
				const now = Date.now();
				if (args.action === "list") return reply(store.list().map((child) => view(child, now)));
				if (args.action === "start") {
					const lane = deps.laneOf(Number(api.conversationId));
					if (lane !== "owner" && lane !== "ops") return reply("a child cannot start children.", true);
					if (!present(args.brief)) return reply("task start needs a brief.", true);
					const started = store.startChild({ startKey: `task-${api.callId}`, parent: lane, brief: args.brief }, now);
					return started.ok ? reply({ id: started.value.id, status: started.value.status }) : reply(started.error, true);
				}
				if (args.id === undefined) return reply(`task ${args.action} needs an id.`, true);
				const child = store.get(args.id);
				if (child === undefined) return reply(`no child ${args.id}.`, true);
				if (args.action === "result") return reply({ id: child.id, status: child.status, answer: child.answer });
				if (args.action === "stop") {
					return store.requestStop(child.id)
						? reply({ id: child.id, stop: "queued" })
						: reply(`child ${child.id} is ${child.status}, not working: nothing to stop.`, true);
				}
				if (!present(args.text)) return reply("task message needs a text.", true);
				const key = `child-${child.id}-msg-${createHash("sha256").update(api.callId).digest("hex").slice(0, 6)}`;
				const sent = store.addMessage(child.id, key, `[wd nhắn con ${child.id}]\n${args.text}`, now);
				return sent.ok ? reply({ id: child.id, message: "queued", lane: childLane(child.id) }) : reply(sent.error, true);
			},
		}),
	];
}
