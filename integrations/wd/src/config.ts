import { existsSync, readFileSync, realpathSync } from "node:fs";
import { homedir } from "node:os";
import { dirname, join, resolve, sep } from "node:path";

export type BoardSettings = {
	readonly url: string;
	readonly token: string | undefined;
	readonly tokenFile: string;
};

export type Config = {
	readonly telegramToken: string;
	readonly ownerChatId: string;
	readonly openaiApiKey: string | undefined;
	readonly hiveApiKey: string | undefined;
	readonly home: string;
	readonly model: string;
	readonly telegramApi: string;
	readonly board?: BoardSettings;
};

export class ConfigError extends Error {}

const REQUIRED_KEYS = ["WD_TELEGRAM_TOKEN", "WD_OWNER_CHAT_ID"] as const;
export const DEFAULT_MODEL = "hive/deepseek-ai/DeepSeek-V4.1-Flash-1017";
const DEFAULT_TELEGRAM_API = "https://api.telegram.org";
const DEFAULT_BOARD_URL = "http://127.0.0.1:8790";

export function parseEnvFile(text: string): Map<string, string> {
	const values = new Map<string, string>();
	for (const raw of text.split(/\r?\n/)) {
		const line = raw.trim();
		if (line === "" || line.startsWith("#")) continue;
		const body = line.startsWith("export ") ? line.slice(7).trimStart() : line;
		const eq = body.indexOf("=");
		if (eq <= 0) continue;
		const name = body.slice(0, eq).trim();
		let value = body.slice(eq + 1).trim();
		const quote = value[0];
		if ((quote === '"' || quote === "'") && value.length >= 2 && value.endsWith(quote)) value = value.slice(1, -1);
		values.set(name, value);
	}
	return values;
}

export function findRepoRoot(from: string): string | undefined {
	let dir = resolve(from);
	for (;;) {
		if (existsSync(join(dir, ".git"))) return dir;
		const parent = dirname(dir);
		if (parent === dir) return undefined;
		dir = parent;
	}
}

function insideDirectory(path: string, root: string): boolean {
	return path === root || path.startsWith(root + sep);
}

function canonical(path: string): string {
	try {
		return realpathSync(path);
	} catch {
		return resolve(path);
	}
}

export function providerOf(model: string): string {
	return model.slice(0, model.indexOf("/"));
}

export type LoadOptions = {
	readonly readFile?: (path: string) => string;
	readonly repoRoot?: string | undefined;
};

export function loadConfig(env: Readonly<Record<string, string | undefined>>, options: LoadOptions = {}): Config {
	const envFile = env.WD_ENV_FILE;
	if (envFile === undefined || envFile === "") throw new ConfigError("missing required key WD_ENV_FILE");
	const repoRoot = "repoRoot" in options ? options.repoRoot : findRepoRoot(import.meta.dirname);
	if (repoRoot !== undefined && insideDirectory(canonical(envFile), canonical(repoRoot))) {
		throw new ConfigError("WD_ENV_FILE must not be inside the repository");
	}
	let text: string;
	try {
		text = (options.readFile ?? ((path) => readFileSync(path, "utf8")))(envFile);
	} catch {
		throw new ConfigError("WD_ENV_FILE cannot be read");
	}
	const file = parseEnvFile(text);
	const secret = (name: string): string => {
		const value = file.get(name);
		if (value === undefined || value === "") throw new ConfigError(`missing required key ${name}`);
		return value;
	};
	const [telegramToken, ownerChatId] = REQUIRED_KEYS.map(secret) as [string, string];
	const openaiApiKey = file.get("OPENAI_API_KEY") || undefined;
	const hiveApiKey = file.get("HIVE_API_KEY") || undefined;
	if (!/^-?\d+$/.test(ownerChatId)) throw new ConfigError("WD_OWNER_CHAT_ID must be an integer");
	const plain = (name: string, fallback: string): string => {
		const value = env[name] ?? file.get(name);
		return value === undefined || value === "" ? fallback : value;
	};
	const model = plain("WD_MODEL", DEFAULT_MODEL);
	if (!/^[^/\s]+\/\S+$/.test(model)) throw new ConfigError("WD_MODEL must look like provider/model");
	return {
		telegramToken,
		ownerChatId,
		openaiApiKey,
		hiveApiKey,
		home: plain("WD_HOME", join(homedir(), ".waggledance", "wd")),
		model,
		telegramApi: plain("WD_TELEGRAM_API", DEFAULT_TELEGRAM_API),
		board: {
			url: plain("TASKBOARD_URL", DEFAULT_BOARD_URL),
			token: plain("TASKBOARD_TOKEN", "") || undefined,
			tokenFile: plain("TASKBOARD_TOKEN_FILE", join(homedir(), ".config", "work-gogl-be", "agents", "wd.token")),
		},
	};
}
