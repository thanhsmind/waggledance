import { createHash } from "node:crypto";
import { defineTool, type ToolRegistration } from "@earendil-works/pi-durable";
import { arr, bool, int, obj, oneOf, opt, str } from "@earendil-works/pi-schema";
import { type BoardCall, BoardNotConfigured } from "../board.ts";

export function boardRequestId(callId: string): string {
	return `wd-${createHash("sha256").update(callId).digest("hex").slice(0, 16)}`;
}

function present(value: unknown): boolean {
	return value !== undefined && value !== null && !(typeof value === "string" && value.trim() === "");
}

function fields(source: Record<string, unknown>): Record<string, unknown> {
	return Object.fromEntries(Object.entries(source).filter(([, value]) => present(value)));
}

function reply(text: string, isError: boolean) {
	return { output: [{ type: "text" as const, text: text === "" ? "(empty reply)" : text }], isError };
}

async function shown(run: () => Promise<unknown>) {
	try {
		return reply(JSON.stringify(await run()), false);
	} catch (error) {
		if (error instanceof BoardNotConfigured) return reply(error.message, true);
		return reply(`board call failed: ${error instanceof Error ? error.message : String(error)}`, true);
	}
}

const task = (key: string) => `/tasks/${encodeURIComponent(key)}`;

export function createBoardTools(board: BoardCall): ToolRegistration[] {
	return [
		defineTool({
			name: "board_me",
			description: "Who the board knows wd as: the member and name behind wd's token.",
			parameters: obj({}),
			replay: "safe",
			execute: () => shown(() => board("GET", "/me")),
		}),
		defineTool({
			name: "board_standard",
			description: "The board standard: the per-action rules, the task template and the subtask template.",
			parameters: obj({}),
			replay: "safe",
			execute: () => shown(() => board("GET", "/standard")),
		}),
		defineTool({
			name: "board_inbox",
			description:
				"Tasks and mentions waiting for wd. since is a time in milliseconds or ISO (default: the last 24 hours); for is me or all. Do not use it for a task a board wake already carries.",
			parameters: obj({ since: opt(str()), for: opt(oneOf(["me", "all"] as const)) }),
			replay: "safe",
			execute: (args) => shown(() => board("GET", "/inbox", fields({ since: args.since, for: args.for }))),
		}),
		defineTool({
			name: "board_list",
			description:
				"List board tasks. status is a comma list; assignee, project and query narrow it; limit caps the count.",
			parameters: obj({
				project: opt(str()),
				status: opt(str()),
				assignee: opt(str()),
				query: opt(str()),
				limit: opt(int({ minimum: 1 })),
			}),
			replay: "safe",
			execute: (args) =>
				shown(() =>
					board(
						"GET",
						"/tasks",
						fields({
							project: args.project,
							status: args.status,
							assignee: args.assignee,
							query: args.query,
							limit: args.limit,
						}),
					),
				),
		}),
		defineTool({
			name: "board_get",
			description:
				"Read one task in full: fields, subtasks, comments, blocked_by and the last wakes. Use it only for what a wake's thiếu: line names, never to re-read a task the wake carries.",
			parameters: obj({ task: str() }),
			replay: "safe",
			execute: (args) => shown(() => board("GET", task(args.task))),
		}),
		defineTool({
			name: "board_update",
			description:
				"Change a task you hold: status (start with progress), blocked_by (task keys you wait on), assignee, or append_description to add text. A task someone else holds is not yours to change.",
			parameters: obj({
				task: str(),
				status: opt(str()),
				blocked_by: opt(arr(str())),
				assignee: opt(str()),
				append_description: opt(str()),
			}),
			execute: (args) =>
				shown(() =>
					board(
						"PATCH",
						task(args.task),
						fields({
							status: args.status,
							blocked_by: args.blocked_by,
							assignee: args.assignee,
							append_description: args.append_description,
						}),
					),
				),
		}),
		defineTool({
			name: "board_comment",
			description:
				"Write a comment on a task: a one-line evidence note, or a question for the owner (pair a question with board_chat). Calling it twice for the same tool call writes one comment.",
			parameters: obj({ task: str(), text: str() }),
			replay: "safe",
			execute: (args, api) =>
				shown(() => board("POST", `${task(args.task)}/comments`, { text: args.text, request_id: boardRequestId(api.callId) })),
		}),
		defineTool({
			name: "board_subtasks",
			description:
				"Add subtasks with titles (each like \"[SUB-01] <hành động>\"), or check one off by passing subtask with done and an optional note.",
			parameters: obj({
				task: str(),
				titles: opt(arr(str())),
				subtask: opt(str()),
				done: opt(bool()),
				note: opt(str()),
			}),
			execute: (args) => {
				if (args.titles !== undefined && args.titles.length > 0) {
					return shown(() => board("POST", `${task(args.task)}/subtasks`, { titles: args.titles }));
				}
				if (!present(args.subtask)) {
					return Promise.resolve(reply("board_subtasks needs titles to add, or subtask to update.", true));
				}
				return shown(() =>
					board(
						"PATCH",
						`${task(args.task)}/subtasks/${encodeURIComponent(args.subtask as string)}`,
						fields({ done: args.done, note: args.note }),
					),
				);
			},
		}),
		defineTool({
			name: "board_finish",
			description:
				"Finish a task with the wake's đóng: line. evidence is required: the path or result that proves it. product, skipped and ask fill the report; status is done or review; handoff names who gets it next and next says what they do. One call writes the report and sets the status.",
			parameters: obj({
				task: str(),
				evidence: str(),
				product: opt(str()),
				skipped: opt(str()),
				ask: opt(str()),
				status: opt(oneOf(["done", "review"] as const)),
				handoff: opt(str()),
				next: opt(str()),
			}),
			replay: "safe",
			execute: (args, api) =>
				shown(() =>
					board(
						"POST",
						`${task(args.task)}/finish`,
						fields({
							evidence: args.evidence,
							product: args.product,
							skipped: args.skipped,
							ask: args.ask,
							status: args.status,
							handoff: args.handoff,
							next: args.next,
							request_id: boardRequestId(api.callId),
						}),
					),
				),
		}),
		defineTool({
			name: "board_create",
			description:
				"Create a task, or a self-reminder for wd. project and title are required; time is HH:MM and due a date.",
			parameters: obj({
				project: str(),
				title: str(),
				description: opt(str()),
				assignee: opt(str()),
				time: opt(str()),
				due: opt(str()),
			}),
			replay: "safe",
			execute: (args, api) =>
				shown(() =>
					board(
						"POST",
						"/tasks",
						fields({
							project: args.project,
							title: args.title,
							description: args.description,
							assignee: args.assignee,
							time: args.time,
							due: args.due,
							request_id: boardRequestId(api.callId),
						}),
					),
				),
		}),
		defineTool({
			name: "board_chat",
			description:
				"Send the owner a question on the board's chat page, with task when it is about one. Use it only to ask for a decision, together with board_comment; never for progress or results.",
			parameters: obj({ text: str(), task: opt(str()) }),
			replay: "safe",
			execute: (args, api) =>
				shown(() => board("POST", "/chat", fields({ text: args.text, task: args.task, request_id: boardRequestId(api.callId) }))),
		}),
	];
}
