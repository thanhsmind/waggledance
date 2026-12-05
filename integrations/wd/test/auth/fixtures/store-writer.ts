import { fileCredentialStore } from "../../../src/auth.ts";

const [home = "", countText = "0", startAtText = "0", mark = ""] = process.argv.slice(2);
const store = fileCredentialStore(home);
await new Promise((resolve) => setTimeout(resolve, Math.max(0, Number(startAtText) - Date.now())));
for (let at = 0; at < Number(countText); at++) {
	await store.modify("openai-codex", async (current) => {
		const marks = (current as { marks?: unknown } | undefined)?.marks;
		await new Promise((resolve) => setImmediate(resolve));
		return {
			type: "oauth",
			access: "synthetic-access",
			refresh: "synthetic-refresh",
			expires: 0,
			marks: [...(Array.isArray(marks) ? marks : []), `${mark}-${at}`],
		};
	});
}
process.stdout.write("done\n");
