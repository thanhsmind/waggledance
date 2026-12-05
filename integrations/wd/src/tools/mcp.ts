import { spawn } from "node:child_process";

export type McpResult = {
	readonly text: string;
	readonly structured: Record<string, unknown> | undefined;
	readonly isError: boolean;
};

export type McpCall = (tool: string, args: Record<string, unknown>, env: Record<string, string>) => Promise<McpResult>;

export const MCP_TIMEOUT_MS = 120_000;

type Reply = {
	result?: { content?: unknown; structuredContent?: unknown; isError?: unknown };
	error?: unknown;
};

function parseReply(stdout: string): Reply | undefined {
	for (const line of stdout.split("\n")) {
		try {
			const reply = JSON.parse(line) as Reply;
			if (reply !== null && typeof reply === "object" && ("result" in reply || "error" in reply)) return reply;
		} catch {}
	}
	return undefined;
}

function contentText(content: unknown): string {
	if (!Array.isArray(content)) return "";
	return content
		.flatMap((part) => (part !== null && typeof part === "object" && typeof part.text === "string" ? [part.text] : []))
		.join(" ");
}

export function readReply(stdout: string, stderr: string): McpResult {
	const reply = parseReply(stdout);
	if (reply === undefined) {
		return { text: `waggledance mcp gave no valid reply. stderr: ${stderr.trim().slice(0, 300)}`, structured: undefined, isError: true };
	}
	if (reply.result === undefined) {
		return { text: `waggledance mcp error: ${JSON.stringify(reply.error).slice(0, 300)}`, structured: undefined, isError: true };
	}
	const structured = reply.result.structuredContent;
	return {
		text: contentText(reply.result.content),
		structured: structured !== null && typeof structured === "object" ? (structured as Record<string, unknown>) : undefined,
		isError: reply.result.isError === true,
	};
}

export const spawnWaggledance: McpCall = (tool, args, env) =>
	new Promise((resolve) => {
		const childEnv: NodeJS.ProcessEnv = { ...process.env, ...env };
		delete childEnv.PASEO_AGENT_ID;
		delete childEnv.PASEO_AGENT_CWD;
		const child = spawn("waggledance", ["mcp"], { env: childEnv, stdio: ["pipe", "pipe", "pipe"] });
		let stdout = "";
		let stderr = "";
		let settled = false;
		const finish = (result: McpResult) => {
			if (settled) return;
			settled = true;
			clearTimeout(timer);
			resolve(result);
		};
		const timer = setTimeout(() => {
			child.kill("SIGKILL");
			finish({ text: `waggledance mcp did not answer within ${MCP_TIMEOUT_MS / 1000}s`, structured: undefined, isError: true });
		}, MCP_TIMEOUT_MS);
		child.stdout.on("data", (chunk) => (stdout += chunk));
		child.stderr.on("data", (chunk) => (stderr += chunk));
		child.on("error", (error) =>
			finish({ text: `cannot run waggledance: ${error.message}`, structured: undefined, isError: true }),
		);
		child.on("close", () => finish(readReply(stdout, stderr)));
		child.stdin.on("error", () => {});
		child.stdin.end(`${JSON.stringify({ jsonrpc: "2.0", id: 1, method: "tools/call", params: { name: tool, arguments: args } })}\n`);
	});
