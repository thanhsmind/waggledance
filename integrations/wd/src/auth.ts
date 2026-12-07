import { chmodSync, closeSync, mkdirSync, openSync, readFileSync, renameSync, unlinkSync, writeSync } from "node:fs";
import { dirname, join } from "node:path";
import { envApiKeyAuth } from "@earendil-works/pi-ai";
import { openAICompletionsApi } from "@earendil-works/pi-ai/api/openai-completions.lazy";
import { type CreateModelsOptions, createModels, createProvider, type Models, type MutableModels } from "@earendil-works/pi-ai/models";
import { openaiProvider } from "@earendil-works/pi-ai/providers/openai";
import { openaiCodexProvider } from "@earendil-works/pi-ai/providers/openai-codex";
import { acquireLock } from "./lock.ts";

const LOCK_WAIT_MS = 30_000;
const LOCK_POLL_MS = 50;

export type CredentialStore = NonNullable<CreateModelsOptions["credentials"]>;
export type Credential = Awaited<ReturnType<Models["login"]>>;
type CredentialInfo = Awaited<ReturnType<CredentialStore["list"]>>[number];
type AuthOperationOptions = NonNullable<Parameters<CredentialStore["read"]>[1]>;

type Reveal = (secret: string) => void;

export function authFile(home: string): string {
	return join(home, "auth.json");
}

function sleep(ms: number): Promise<void> {
	return new Promise((resolve) => setTimeout(resolve, ms));
}

function parseCredential(value: unknown): Credential | undefined {
	if (typeof value !== "object" || value === null) return undefined;
	const type = (value as { type?: unknown }).type;
	return type === "api_key" || type === "oauth" ? (value as Credential) : undefined;
}

function readAll(path: string): Record<string, Credential> {
	let text: string;
	try {
		text = readFileSync(path, "utf8");
	} catch (error) {
		if ((error as NodeJS.ErrnoException).code === "ENOENT") return {};
		throw new Error("wd credential file cannot be read");
	}
	let parsed: unknown;
	try {
		parsed = JSON.parse(text);
	} catch {
		throw new Error("wd credential file is not valid JSON");
	}
	if (typeof parsed !== "object" || parsed === null || Array.isArray(parsed)) throw new Error("wd credential file is not an object");
	const out: Record<string, Credential> = {};
	for (const [id, value] of Object.entries(parsed)) {
		const credential = parseCredential(value);
		if (credential !== undefined) out[id] = credential;
	}
	return out;
}

function writeAll(path: string, all: Record<string, Credential>): void {
	mkdirSync(dirname(path), { recursive: true, mode: 0o700 });
	const temp = `${path}.${process.pid}.tmp`;
	const fd = openSync(temp, "w", 0o600);
	try {
		writeSync(fd, JSON.stringify(all));
	} finally {
		closeSync(fd);
	}
	chmodSync(temp, 0o600);
	try {
		renameSync(temp, path);
	} catch (error) {
		unlinkSync(temp);
		throw error;
	}
}

function secretsOf(credential: Credential): string[] {
	const values = credential.type === "api_key" ? [credential.key] : [credential.access, credential.refresh];
	return values.filter((value): value is string => typeof value === "string" && value !== "");
}

async function takeLock(path: string): Promise<() => void> {
	const deadline = Date.now() + LOCK_WAIT_MS;
	for (;;) {
		try {
			return acquireLock(path);
		} catch (error) {
			if (Date.now() >= deadline) throw error;
			await sleep(LOCK_POLL_MS);
		}
	}
}

export function fileCredentialStore(home: string, reveal: Reveal = () => {}): CredentialStore {
	const path = authFile(home);
	const lockPath = `${path}.lock`;
	const chains = new Map<string, Promise<unknown>>();

	const seen = (credential: Credential | undefined): Credential | undefined => {
		if (credential !== undefined) for (const secret of secretsOf(credential)) reveal(secret);
		return credential;
	};

	const exclusive = <T>(providerId: string, task: () => Promise<T>, options?: AuthOperationOptions): Promise<T> => {
		const run = async (): Promise<T> => {
			options?.signal?.throwIfAborted();
			mkdirSync(home, { recursive: true, mode: 0o700 });
			const release = await takeLock(lockPath);
			try {
				return await task();
			} finally {
				release();
			}
		};
		const previous = chains.get(providerId) ?? Promise.resolve();
		const next = previous.then(run, run);
		chains.set(
			providerId,
			next.catch(() => {}),
		);
		return next;
	};

	return {
		async read(providerId) {
			return seen(readAll(path)[providerId]);
		},
		async list(): Promise<readonly CredentialInfo[]> {
			return Object.entries(readAll(path)).map(([providerId, credential]) => ({ providerId, type: credential.type }));
		},
		modify(providerId, fn, options) {
			return exclusive(
				providerId,
				async () => {
					const all = readAll(path);
					const next = await fn(all[providerId]);
					if (next === undefined) return seen(all[providerId]);
					writeAll(path, { ...all, [providerId]: next });
					return seen(next);
				},
				options,
			);
		},
		delete(providerId, options) {
			return exclusive(
				providerId,
				async () => {
					const { [providerId]: _gone, ...rest } = readAll(path);
					writeAll(path, rest);
				},
				options,
			);
		},
	};
}

export const HIVE_BASE_URL = "https://api-cdn.thehive.ai/api/v3";

export function hiveProvider() {
	return createProvider({
		id: "hive",
		name: "TheHive",
		baseUrl: HIVE_BASE_URL,
		auth: { apiKey: envApiKeyAuth("Hive API key", ["HIVE_API_KEY"]) },
		api: openAICompletionsApi(),
		models: [
			{
				id: "deepseek-ai/DeepSeek-V4.1-Flash-1017",
				name: "DeepSeek V4.1 Flash (Hive)",
				api: "openai-completions",
				provider: "hive",
				baseUrl: HIVE_BASE_URL,
				reasoning: false,
				input: ["text", "image"],
				cost: { input: 0, output: 0, cacheRead: 0, cacheWrite: 0 },
				contextWindow: 1000000,
				maxTokens: 384000,
				compat: { supportsStore: false, maxTokensField: "max_tokens" },
				type: "chat",
			},
		],
	});
}

export function createWdModels(store: CredentialStore): MutableModels {
	const models = createModels({ credentials: store });
	models.setProvider(openaiProvider());
	models.setProvider(openaiCodexProvider());
	models.setProvider(hiveProvider());
	return models;
}

export async function hasCredential(store: CredentialStore, models: MutableModels, providerId: string): Promise<boolean> {
	if ((await store.read(providerId)) !== undefined) return true;
	return (await models.getAuth(providerId)) !== undefined;
}
