import { closeSync, linkSync, openSync, readFileSync, statSync, unlinkSync, writeSync } from "node:fs";
import { randomBytes } from "node:crypto";

const UNSTAMPED_STALE_MS = 10_000;

function alive(pid: number): boolean {
	try {
		process.kill(pid, 0);
		return true;
	} catch (error) {
		return (error as NodeJS.ErrnoException).code === "EPERM";
	}
}

function quietly(task: () => void): void {
	try {
		task();
	} catch {}
}

function holderOf(path: string): { text: string; held: boolean } | undefined {
	try {
		const text = readFileSync(path, "utf8");
		const pid = Number.parseInt(text, 10);
		if (Number.isInteger(pid) && pid > 0) return { text, held: alive(pid) };
		return { text, held: Date.now() - statSync(path).mtimeMs < UNSTAMPED_STALE_MS };
	} catch (error) {
		if ((error as NodeJS.ErrnoException).code === "ENOENT") return undefined;
		throw error;
	}
}

export function acquireLock(path: string): () => void {
	const stamp = `${path}.${process.pid}.${randomBytes(4).toString("hex")}.tmp`;
	const fd = openSync(stamp, "wx", 0o600);
	try {
		writeSync(fd, String(process.pid));
	} finally {
		closeSync(fd);
	}
	try {
		for (let attempt = 0; attempt < 3; attempt++) {
			try {
				linkSync(stamp, path);
				return () => quietly(() => unlinkSync(path));
			} catch (error) {
				if ((error as NodeJS.ErrnoException).code !== "EEXIST") throw error;
			}
			const holder = holderOf(path);
			if (holder === undefined) continue;
			if (holder.held) {
				const pid = Number.parseInt(holder.text, 10);
				throw new Error(Number.isInteger(pid) ? `another wd process (pid ${pid}) owns this home` : "another wd process owns this home");
			}
			if (holderOf(path)?.text === holder.text) quietly(() => unlinkSync(path));
		}
		throw new Error("could not take the wd home lock");
	} finally {
		quietly(() => unlinkSync(stamp));
	}
}
