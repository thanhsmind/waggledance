import { callTool } from "../../tools/scratch.ts";
import { boardOn, openBoardWd } from "../fake.ts";

const env = (key: string) => {
	const value = process.env[key];
	if (value === undefined) throw new Error(`${key} is not set`);
	return value;
};

const wd = await openBoardWd(
	env("WD_HOME"),
	[callTool(env("WD_TOOL"), JSON.parse(env("WD_ARGS")) as Record<string, unknown>, env("WD_CALL_ID"))],
	boardOn(env("WD_BOARD_URL"), env("WD_TOKEN_FILE")),
);
process.stdout.write("started\n");
await wd.ask(env("WD_TEXT"), env("WD_REQUEST_ID"));
process.stdout.write("settled before the crash\n");
