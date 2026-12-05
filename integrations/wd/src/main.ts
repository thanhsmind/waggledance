import { createModels } from "@earendil-works/pi-ai/models";
import { openaiProvider } from "@earendil-works/pi-ai/providers/openai";
import { startWd } from "./app.ts";
import { ConfigError, loadConfig } from "./config.ts";
import { createLogger, describeError } from "./log.ts";

function bootLog(line: string): void {
	process.stderr.write(`${line}\n`);
}

let config;
try {
	config = loadConfig(process.env);
} catch (error) {
	bootLog(`wd: ${describeError(error)}`);
	process.exit(error instanceof ConfigError ? 2 : 1);
}

process.env.OPENAI_API_KEY = config.openaiApiKey;
const log = createLogger([config.telegramToken, config.openaiApiKey, config.ownerChatId, config.board?.token ?? ""], bootLog);
const models = createModels();
models.setProvider(openaiProvider());

let wd;
try {
	wd = await startWd({ config, models, log });
} catch (error) {
	log(`wd: could not start: ${describeError(error)}`);
	process.exit(1);
}

const stop = () => {
	void wd.stop();
};
process.once("SIGTERM", stop);
process.once("SIGINT", stop);
log("wd started");
await wd.closed;
log("wd stopped");
