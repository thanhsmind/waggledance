import fs from "node:fs";
import { syncBuiltinESMExports } from "node:module";

const [home = "", goFile = "", mark = ""] = process.argv.slice(2);
const original = fs.writeSync as (...args: unknown[]) => number;
const nap = new Int32Array(new SharedArrayBuffer(4));
fs.writeSync = ((fd: number, data: unknown, ...rest: unknown[]) => {
	if (data === String(process.pid)) {
		original(1, "unstamped\n");
		const deadline = Date.now() + 10_000;
		while (!fs.existsSync(goFile) && Date.now() < deadline) Atomics.wait(nap, 0, 0, 20);
	}
	return original(fd, data, ...rest);
}) as typeof fs.writeSync;
syncBuiltinESMExports();

const { fileCredentialStore } = await import("../../../src/auth.ts");
await fileCredentialStore(home).modify("openai-codex", async (current) => {
	const marks = (current as { marks?: unknown } | undefined)?.marks;
	return { type: "oauth", access: "synthetic-access", refresh: "synthetic-refresh", expires: 0, marks: [...(Array.isArray(marks) ? marks : []), mark] };
});
process.stdout.write("finished\n");
