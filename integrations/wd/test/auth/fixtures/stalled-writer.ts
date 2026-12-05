import fs from "node:fs";
import { syncBuiltinESMExports } from "node:module";

const [home = "", access = ""] = process.argv.slice(2);
const original = fs.writeSync as (...args: unknown[]) => number;
fs.writeSync = ((fd: number, data: unknown, ...rest: unknown[]) => {
	if (typeof data === "string" && data.startsWith("{")) {
		original(1, "paused\n");
		Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0);
	}
	return original(fd, data, ...rest);
}) as typeof fs.writeSync;
syncBuiltinESMExports();

const { fileCredentialStore } = await import("../../../src/auth.ts");
await fileCredentialStore(home).modify("openai-codex", async () => ({
	type: "oauth",
	access,
	refresh: "synthetic-refresh-new",
	expires: Date.now() + 3_600_000,
}));
process.stdout.write("finished\n");
