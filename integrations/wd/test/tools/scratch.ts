import { fauxAssistantMessage, type FauxResponseStep, fauxToolCall } from "@earendil-works/pi-ai/providers/faux";
import type { SubmissionId } from "@earendil-works/pi-durable";
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { accessSync, constants, mkdirSync, mkdtempSync, readFileSync, realpathSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { delimiter, dirname, join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { context, openWdHarness, type WdHarness } from "../../src/harness.ts";
import { Spool } from "../../src/spool.ts";
import type { McpCall } from "../../src/tools/mcp.ts";
import { fakeModel, lastUserText } from "../support.ts";

export const PROJECT = "throwaway";
export const MODEL = "openai/gpt-6-astra";

export type SpyCall = {
	readonly caller: string;
	readonly origin: string;
	readonly tool: string;
	readonly args: Record<string, unknown>;
};

export type Run = {
	readonly id: string;
	readonly project_id: string;
	readonly request_id: string | null;
	readonly caller: string | null;
	readonly status: string;
};

export type ToolSeen = { readonly isError: boolean; readonly text: string; readonly details: unknown };

function realWaggledance(): string {
	const named = process.env.WAGGLEDANCE_BIN;
	const candidates = named !== undefined && named !== "" ? [named] : (process.env.PATH ?? "").split(delimiter).map((dir) => join(dir, "waggledance"));
	const found = candidates.find((path) => {
		try {
			accessSync(path, constants.X_OK);
			return true;
		} catch {
			return false;
		}
	});
	assert.ok(found !== undefined, "the real waggledance binary is on PATH or named by WAGGLEDANCE_BIN");
	return realpathSync(found);
}

export function openScratch() {
	const binary = realWaggledance();
	const root = realpathSync(mkdtempSync(join(tmpdir(), "wd-tools-")));
	const home = join(root, "home");
	const bin = join(root, "bin");
	const spyLog = join(root, "spy.jsonl");
	mkdirSync(join(home, ".waggledance"), { recursive: true });
	mkdirSync(bin);
	writeFileSync(spyLog, "");
	writeFileSync(
		join(bin, "waggledance"),
		[
			"#!/bin/sh",
			"input=$(cat)",
			`printf '{"caller":"%s","origin":"%s","request":%s}\\n' "$WAGGLEDANCE_CALLER" "$WAGGLEDANCE_ORIGIN" "$input" >> '${spyLog}'`,
			`printf '%s\\n' "$input" | exec '${binary}' "$@"`,
			"",
		].join("\n"),
		{ mode: 0o755 },
	);
	writeFileSync(
		join(home, ".waggledance", "config.toml"),
		`[paseo]\nenabled = true\nbinary = "${join(root, "no-paseo")}"\n`,
	);
	for (const key of Object.keys(process.env)) {
		if (key.startsWith("PASEO_") || key.startsWith("WAGGLEDANCE_")) delete process.env[key];
	}
	process.env.HOME = home;
	process.env.PATH = [bin, dirname(process.execPath), "/usr/bin", "/bin"].join(delimiter);
	assert.ok(home.startsWith(realpathSync(tmpdir())), "the scratch HOME is under the temp dir");

	const cli = (args: string[]) => execFileSync(binary, args, { env: process.env, encoding: "utf8", stdio: ["ignore", "pipe", "pipe"] });
	const project = join(root, PROJECT);
	mkdirSync(project);
	execFileSync("git", ["init", "-q", project]);
	cli(["register", project, "--name", PROJECT]);
	const projects = JSON.parse(cli(["projects"])) as { projects: { id: string }[] };
	assert.deepEqual(
		projects.projects.map((entry) => entry.id),
		[PROJECT],
	);

	const registry = join(home, ".waggledance", "registry.db");
	const read = <T>(sql: string, ...params: string[]): T[] => {
		const db = new DatabaseSync(registry, { readOnly: true });
		try {
			return db.prepare(sql).all(...params) as T[];
		} finally {
			db.close();
		}
	};

	return {
		root,
		home,
		wdHome: (name: string) => join(root, `wd-${name}`),
		runs: (): Run[] => (JSON.parse(cli(["runs", "--full"])) as { runs: Run[] }).runs,
		runRows: (): Run[] => read<Run>("select id, project_id, request_id, caller, status from runs order by created_at"),
		taskOrigin: (corr: string) => read<{ origin: string | null }>("select origin from tasks where corr = ?", corr)[0]?.origin,
		giveLeader: (corr: string, leader: string) => {
			const db = new DatabaseSync(registry);
			try {
				const changed = db.prepare("update tasks set leader_id = ? where corr = ?").run(leader, corr).changes;
				assert.equal(changed, 1, `task ${corr} exists`);
			} finally {
				db.close();
			}
		},
		spyCalls: (): SpyCall[] =>
			readFileSync(spyLog, "utf8")
				.split("\n")
				.filter((line) => line !== "")
				.map((line) => {
					const entry = JSON.parse(line) as {
						caller: string;
						origin: string;
						request: { params: { name: string; arguments: Record<string, unknown> } };
					};
					return { caller: entry.caller, origin: entry.origin, tool: entry.request.params.name, args: entry.request.params.arguments };
				}),
	};
}

export type Scratch = ReturnType<typeof openScratch>;

export const callTool = (tool: string, args: Record<string, unknown>, id: string): FauxResponseStep =>
	fauxAssistantMessage(fauxToolCall(tool, args, { id }), { stopReason: "toolUse" });

export function answerAfterTool(seen: ToolSeen[]): FauxResponseStep {
	return (transcript) => {
		const result = transcript.messages.filter((entry) => entry.role === "toolResult").at(-1);
		if (result === undefined) return fauxAssistantMessage(`no tool result for: ${lastUserText(transcript)}`);
		const text = result.content.flatMap((block) => (block.type === "text" ? [block.text] : [])).join("");
		seen.push({ isError: result.isError, text, details: result.details });
		return fauxAssistantMessage(text);
	};
}

export async function openWd(home: string, steps: FauxResponseStep[], waggledance?: McpCall) {
	mkdirSync(home, { recursive: true });
	const { models, faux } = fakeModel(steps);
	const spool = Spool.open(join(home, "spool.db"));
	const reports: string[] = [];
	const wd: WdHarness = await openWdHarness({
		home,
		model: MODEL,
		models,
		spool,
		onFailure: (error) => reports.push(`failure ${String(error)}`),
		onReport: (kind) => reports.push(kind),
		...(waggledance === undefined ? {} : { waggledance }),
	});
	return {
		wd,
		faux,
		reports,
		ask: async (text: string, requestId: string) => {
			const submitted = await wd.owner.submit({ type: "input", content: text, requestId }, context);
			const submission = await wd.harness.submission(Number(submitted.id) as SubmissionId, context);
			assert.ok(submission !== undefined, "the submission exists");
			return submission.wait(context);
		},
		close: async () => {
			await wd.close();
			spool.close();
		},
	};
}

