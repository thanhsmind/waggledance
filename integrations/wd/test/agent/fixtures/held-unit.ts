import { createModels } from "@earendil-works/pi-ai/models";
import { fauxAssistantMessage, fauxProvider } from "@earendil-works/pi-ai/providers/faux";
import { existsSync } from "node:fs";
import { startWd } from "../../../src/app.ts";
import { loadConfig } from "../../../src/config.ts";
import { createLogger } from "../../../src/log.ts";
import { lastUserText } from "../../support.ts";

const config = loadConfig(process.env);
const log = createLogger([config.telegramToken, config.openaiApiKey, config.ownerChatId], (line) =>
	process.stderr.write(`${line}\n`),
);
const release = process.env.WD_TEST_RELEASE ?? "";
const reply = process.env.WD_TEST_REPLY ?? "";
const faux = fauxProvider({ provider: "hive", models: [{ id: "deepseek-ai/DeepSeek-V4.1-Flash-1017" }] });
faux.setResponses(
	Array.from({ length: 10 }, () => async (context: Parameters<typeof lastUserText>[0]) => {
		process.stdout.write(`model-called ${JSON.stringify(lastUserText(context))}\n`);
		while (!existsSync(release)) await new Promise((resolve) => setTimeout(resolve, 20));
		process.stdout.write(`model-released ${Date.now()}\n`);
		return fauxAssistantMessage(reply);
	}),
);
const models = createModels();
models.setProvider(faux.provider);

const wd = await startWd({ config, models, log, timing: { drainMs: 20, pollSeconds: 0, retryDelayMs: 10, typingMs: 1000 } });
process.once("SIGTERM", () => void wd.stop());
process.stdout.write("started\n");
await wd.closed;
process.stdout.write(`model-calls ${faux.state.callCount}\n`);
