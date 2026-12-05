import type { NewSpoolRow } from "./spool.ts";

export type Update = {
	readonly update_id: number;
	readonly message?: {
		readonly text?: string;
		readonly chat?: { readonly id?: number };
	};
};

export const TELEGRAM_LIMIT = 4096;

export function inboundRow(update: Update, ownerChatId: string): NewSpoolRow | undefined {
	const message = update.message;
	if (message?.chat?.id === undefined || String(message.chat.id) !== ownerChatId) return undefined;
	if (typeof message.text !== "string" || message.text === "") return undefined;
	return {
		key: `tg-${update.update_id}`,
		source: "telegram",
		text: message.text,
		deliver: true,
		conversation: "owner",
	};
}

export function splitParts(text: string, limit: number = TELEGRAM_LIMIT): string[] {
	const parts: string[] = [];
	let start = 0;
	while (start < text.length) {
		let end = Math.min(start + limit, text.length);
		if (end < text.length) {
			const last = text.charCodeAt(end - 1);
			if (last >= 0xd800 && last <= 0xdbff) end -= 1;
		}
		parts.push(text.slice(start, end));
		start = end;
	}
	return parts;
}

export class TelegramError extends Error {}

export type Telegram = {
	getUpdates(offset: number | undefined, timeoutSeconds: number, signal: AbortSignal): Promise<Update[]>;
	sendMessage(chatId: string, text: string): Promise<void>;
	sendTyping(chatId: string): Promise<void>;
};

type Envelope<T> = { ok: boolean; result?: T; description?: string };

export function createTelegram(options: {
	readonly token: string;
	readonly api: string;
	readonly fetch?: typeof fetch;
}): Telegram {
	const doFetch = options.fetch ?? fetch;
	const call = async <T>(method: string, body: object, signal?: AbortSignal): Promise<T> => {
		let response: Response;
		try {
			response = await doFetch(`${options.api}/bot${options.token}/${method}`, {
				method: "POST",
				headers: { "content-type": "application/json" },
				body: JSON.stringify(body),
				...(signal === undefined ? {} : { signal }),
			});
		} catch {
			if (signal?.aborted) throw new TelegramError(`${method} aborted`);
			throw new TelegramError(`${method} unreachable`);
		}
		let envelope: Envelope<T>;
		try {
			envelope = (await response.json()) as Envelope<T>;
		} catch {
			throw new TelegramError(`${method} returned status ${response.status} with no JSON body`);
		}
		if (!envelope.ok) {
			throw new TelegramError(`${method} refused with status ${response.status}: ${envelope.description ?? "no description"}`);
		}
		return envelope.result as T;
	};
	return {
		getUpdates: (offset, timeoutSeconds, signal) =>
			call<Update[]>(
				"getUpdates",
				{ timeout: timeoutSeconds, allowed_updates: ["message"], ...(offset === undefined ? {} : { offset }) },
				signal,
			),
		sendMessage: async (chatId, text) => {
			await call("sendMessage", { chat_id: chatId, text });
		},
		sendTyping: async (chatId) => {
			await call("sendChatAction", { chat_id: chatId, action: "typing" });
		},
	};
}
