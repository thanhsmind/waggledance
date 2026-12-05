import { spawnWaggledance } from "../../../src/tools/mcp.ts";
import { callTool, openWd } from "../scratch.ts";

const env = (key: string) => {
	const value = process.env[key];
	if (value === undefined) throw new Error(`${key} is not set`);
	return value;
};

const hang = new Promise<never>(() => {});
const wd = await openWd(
	env("WD_HOME"),
	[callTool(env("WD_TOOL"), JSON.parse(env("WD_ARGS")) as Record<string, unknown>, env("WD_CALL_ID"))],
	async (tool, args, callEnv) => {
		const result = await spawnWaggledance(tool, args, callEnv);
		process.stdout.write(`${JSON.stringify({ called: tool, result })}\n`);
		return hang;
	},
);
process.stdout.write("started\n");
await wd.ask(env("WD_TEXT"), env("WD_REQUEST_ID"));
process.stdout.write("settled before the crash\n");
