import { createModels } from "@earendil-works/pi-ai/models";
import { fauxAssistantMessage, fauxProvider } from "@earendil-works/pi-ai/providers/faux";
import { startWd } from "../../src/app.ts";
import { loadConfig } from "../../src/config.ts";
import { createLogger } from "../../src/log.ts";
import { lastUserText } from "../support.ts";

const config = loadConfig(process.env);
const log = createLogger([config.telegramToken, config.openaiApiKey, config.ownerChatId], (line) =>
	process.stderr.write(`${line}\n`),
);
const faux = fauxProvider({ provider: "hive", models: [{ id: "deepseek-ai/DeepSeek-V4.1-Flash-1017" }] });
const reply = process.env.WD_TEST_REPLY ?? "";
const mode = process.env.WD_TEST_MODE;
const step = (context: Parameters<typeof lastUserText>[0]) => {
	if (mode === "block") {
		process.stdout.write("model-called\n");
		return new Promise<never>(() => {});
	}
	if (lastUserText(context) === "leak") {
		throw new Error(`401 Incorrect API key provided: ${config.openaiApiKey} for chat ${config.ownerChatId}`);
	}
	return fauxAssistantMessage(reply);
};
faux.setResponses(Array.from({ length: 40 }, () => step));
const models = createModels();
models.setProvider(faux.provider);

const wd = await startWd({
	config,
	models,
	log,
	timing: { drainMs: 20, pollSeconds: 0, retryDelayMs: 10, typingMs: 1000 },
});
process.once("SIGTERM", () => void wd.stop());
process.stdout.write("started\n");
await wd.closed;
process.stdout.write(`model-calls ${faux.state.callCount}\n`);
