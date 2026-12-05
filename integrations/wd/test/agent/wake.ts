import type { FauxResponseStep } from "@earendil-works/pi-ai/providers/faux";
import { spawn } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync } from "node:fs";
import { join } from "node:path";
import { startWd } from "../../src/app.ts";
import { config, fakeModel, fakeTelegram, PACKAGE_DIR, timing } from "../support.ts";

export const CLI = join(PACKAGE_DIR, "src", "cli.ts");

export const SILENT_INSTRUCTION = "Đối chiếu báo cáo này với đúng task bạn đã giao cho waggledance, rồi xử lý ngay nơi task đó xuất phát";
export const REPORT_INSTRUCTION = "Đối chiếu báo cáo này với đúng task bạn đã giao cho waggledance, rồi viết tin nhắn người dùng sẽ đọc trên Telegram";

export function wakeFrame(corr: string, seq: number, body: string, instruction = SILENT_INSTRUCTION): string {
	return `${instruction}: [waggledance#${corr} #${seq}] throwaway — kết quả: ${body}`;
}

export function expectedKey(seq: number, frame: string): string {
	return `inbox-${seq}-${createHash("sha256").update(frame).digest("hex").slice(0, 12)}`;
}

export function wakeArgv(frame: string, delivery: { deliver: boolean; replyTo?: string }): string[] {
	const argv = ["agent", "--agent", "wd", "--message", frame];
	if (delivery.deliver) argv.push("--deliver", "--channel", "telegram");
	argv.push("--json");
	if (delivery.deliver && delivery.replyTo !== undefined) argv.push("--reply-to", delivery.replyTo);
	return argv;
}

export type Exit = { readonly code: number | null; readonly stdout: string; readonly stderr: string };

export function runWd(args: string[], env: Record<string, string>, stdin = ""): Promise<Exit> {
	return new Promise((resolve, reject) => {
		const child = spawn(process.execPath, ["--experimental-strip-types", "--no-warnings", CLI, ...args], {
			cwd: PACKAGE_DIR,
			env: { PATH: process.env.PATH ?? "", HOME: process.env.HOME ?? "", ...env },
			stdio: ["pipe", "pipe", "pipe"],
		});
		let stdout = "";
		let stderr = "";
		child.stdout.on("data", (chunk) => (stdout += chunk));
		child.stderr.on("data", (chunk) => (stderr += chunk));
		child.on("error", reject);
		child.on("close", (code) => resolve({ code, stdout, stderr }));
		child.stdin.end(stdin);
	});
}

export function lastJson(stdout: string): Record<string, unknown> {
	const line = stdout.trim().split("\n").at(-1) ?? "";
	return JSON.parse(line) as Record<string, unknown>;
}

export const spoolExists = (home: string) => existsSync(join(home, "spool.db"));

export async function startUnit(home: string, replies: FauxResponseStep[] | string[]) {
	const telegram = await fakeTelegram([]);
	const { models, faux } = fakeModel(replies);
	const log: string[] = [];
	const wd = await startWd({ config: config(home, telegram.api), models, log: (line) => log.push(line), fetch, timing });
	return {
		telegram,
		faux,
		log,
		stop: async () => {
			await wd.stop();
			await telegram.close();
		},
	};
}
