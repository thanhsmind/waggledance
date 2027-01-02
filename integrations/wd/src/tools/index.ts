import { createHash } from "node:crypto";
import { defineTool, type ToolRegistration } from "@earendil-works/pi-durable";
import { bool, obj, oneOf, opt, str } from "@earendil-works/pi-schema";
import type { BoardCall } from "../board.ts";
import { createBoardTools } from "./board.ts";
import { type ChildrenDeps, createChildrenTools } from "./children.ts";
import type { McpCall, McpResult } from "./mcp.ts";
import { createMemoryTools, type MemoryDeps } from "./memory.ts";
import { createScheduleTools, type ScheduleDeps } from "./schedule.ts";
import type { Lane } from "../spool.ts";

export const ORIGINS = ["telegram", "board", "cron", "session"] as const;
export type Origin = (typeof ORIGINS)[number];

export type WdToolDeps = {
	readonly call: McpCall;
	readonly originOf: (conversationId: number) => Origin;
	readonly board: BoardCall;
	readonly schedule?: ScheduleDeps;
	readonly memory?: MemoryDeps;
	readonly children?: ChildrenDeps;
};

const AS_WD = { WAGGLEDANCE_CALLER: "wd" };

export function corrFor(callId: string): string {
	return `t-${createHash("sha256").update(callId).digest("hex").slice(0, 6)}`;
}

export function originFromSource(source: string | undefined, lane: Lane): Origin {
	if (source === "schedule" || source === "child") return lane === "owner" ? "telegram" : "cron";
	return ORIGINS.find((origin) => origin === source) ?? (lane === "owner" ? "telegram" : "session");
}

function present(value: string | undefined): value is string {
	return value !== undefined && value.trim() !== "";
}

function shown(result: McpResult) {
	const body = result.structured === undefined ? result.text : `${result.text}\n${JSON.stringify(result.structured)}`.trim();
	return { output: [{ type: "text" as const, text: body === "" ? "(empty reply)" : body }], isError: result.isError };
}

function refused(text: string) {
	return { output: [{ type: "text" as const, text }], isError: true };
}

export function createWdTools(deps: WdToolDeps): ToolRegistration[] {
	const projectScoped = (name: string, tool: string, description: string) =>
		defineTool({
			name,
			description,
			parameters: obj({ project: opt(str()) }),
			execute: async (args) => shown(await deps.call(tool, present(args.project) ? { project: args.project } : {}, {})),
		});

	const textFollowUp = (name: string, description: string) =>
		defineTool({
			name,
			description,
			parameters: obj({ corr: str(), text: str() }),
			execute: async (args) => shown(await deps.call("waggledance_task", { corr: args.corr, action: name, text: args.text }, AS_WD)),
		});

	return [
		defineTool({
			name: "projects",
			description:
				"List the projects registered with waggledance. Use it to find the exact project id before handing work to a leader.",
			parameters: obj({}),
			execute: async () => shown(await deps.call("waggledance_projects", {}, {})),
		}),
		projectScoped(
			"state",
			"waggledance_ask_state",
			"Read one project's current state: its tasks, its leaders and their runs, and the live panes. Pass a project id, or leave it out to see every project.",
		),
		projectScoped(
			"runs",
			"waggledance_runs",
			"List the runs waggledance dispatched, newest first. Pass a project id to see only that project's runs.",
		),
		defineTool({
			name: "facts",
			description:
				"Read one project's version, HEAD, tag, release and latest run results without starting a leader. Each part names its source, and unverified lists what the answer does not prove. Set remote to true when the question is about what is pushed or released.",
			parameters: obj({ project: str(), remote: opt(bool()) }),
			execute: async (args) => {
				if (!present(args.project)) return refused("facts needs a project id.");
				return shown(await deps.call("waggledance_facts", { project: args.project, remote: args.remote === true }, {}));
			},
		}),
		defineTool({
			name: "handoff",
			description:
				"Hand a task to a project's leader. Use it for work that needs that project's leader, or when the owner asks for it; answer progress, version, release and result questions yourself with facts, state and runs. Write the task so the leader can act on it without asking you anything: the goal, the owner's own words, and every limit with who set it. Mark a way of working as a suggestion unless the owner required it. The reply holds the corr, a short id like t-1a2b3c: keep it, because reply, redo, accept and permit all need it to follow this task up. Calling handoff twice for the same tool call does not queue a second run.",
			parameters: obj({ project: str(), task: str() }),
			replay: "safe",
			execute: async (args, api) => {
				if (!present(args.project) || !present(args.task)) return refused("handoff needs a project id and a task text.");
				const corr = corrFor(api.callId);
				const origin = deps.originOf(Number(api.conversationId));
				const result = await deps.call(
					"waggledance_dispatch",
					{ project: args.project, task: args.task, leader: true, request_id: corr },
					{ ...AS_WD, WAGGLEDANCE_ORIGIN: origin },
				);
				if (result.isError) return shown(result);
				return shown({ ...result, text: `corr ${corr}. ${result.text}` });
			},
		}),
		textFollowUp(
			"reply",
			"Pass the owner's answer to a leader that asked a question. corr is the id handoff returned; text is the owner's words, unchanged.",
		),
		textFollowUp(
			"redo",
			"Ask a leader to do the finished work again. corr is the id handoff returned; text says what was wrong or what to change.",
		),
		defineTool({
			name: "accept",
			description:
				"Tell a leader that the owner accepted its result and the task can close. corr is the id handoff returned. Use it only after the owner said so.",
			parameters: obj({ corr: str() }),
			execute: async (args) => shown(await deps.call("waggledance_task", { corr: args.corr, action: "accept" }, AS_WD)),
		}),
		defineTool({
			name: "permit",
			description:
				"Pass the owner's allow or deny to a leader's permission request. corr is the id handoff returned and req_id is the id of that permission request, which the leader's message names. Without req_id nothing is sent.",
			parameters: obj({ answer: oneOf(["allow", "deny"] as const), corr: str(), req_id: opt(str()) }),
			execute: async (args) => {
				if (!present(args.req_id)) return refused("permit needs req_id, the id of the permission request. Nothing was sent.");
				return shown(
					await deps.call("waggledance_task", { corr: args.corr, action: args.answer, req_id: args.req_id }, AS_WD),
				);
			},
		}),
		...createBoardTools(deps.board),
		...createScheduleTools(deps.schedule),
		...createMemoryTools(deps.memory),
		...createChildrenTools(deps.children),
	];
}
