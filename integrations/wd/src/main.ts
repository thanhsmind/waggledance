import { startWd } from "./app.ts";
import { createWdModels, fileCredentialStore, hasCredential } from "./auth.ts";
import { ConfigError, loadConfig, providerOf } from "./config.ts";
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

if (config.openaiApiKey !== undefined) process.env.OPENAI_API_KEY = config.openaiApiKey;
if (config.hiveApiKey !== undefined) process.env.HIVE_API_KEY = config.hiveApiKey;
const log = createLogger([config.telegramToken, config.ownerChatId, ...[config.openaiApiKey, config.hiveApiKey].filter((key) => key !== undefined)], bootLog);
const store = fileCredentialStore(config.home, log.hide);
const models = createWdModels(store);
const provider = providerOf(config.model);
try {
	if (!(await hasCredential(store, models, provider))) {
		bootLog(provider === "hive" ? "wd: no credential for hive: put HIVE_API_KEY in WD_ENV_FILE" : `wd: no credential for ${provider}: run wd login`);
		process.exit(2);
	}
} catch (error) {
	log(`wd: could not read credentials: ${describeError(error)}`);
	process.exit(1);
}

let wd;
try {
	wd = await startWd({ config, models, log, hide: log.hide });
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
