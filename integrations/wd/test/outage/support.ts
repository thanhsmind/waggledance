import { fauxAssistantMessage } from "@earendil-works/pi-ai/providers/faux";

export const USAGE_LIMIT = "You have hit your ChatGPT usage limit (plus plan). Try again in ~42 min.";
export const REFUSED = "Codex error: The 'gpt-6-astra' model is not supported when using Codex with a ChatGPT account.";
export const RAW_FRAGMENTS = ["Codex error", "gpt-6-astra", "not supported", "ChatGPT usage limit", "Try again", "plus plan"];

export const modelError = (text: string) => fauxAssistantMessage("", { stopReason: "error", errorMessage: text });

export function skewClock() {
	const real = Date.now;
	let offset = 0;
	Date.now = () => real() + offset;
	return {
		advance: (ms: number) => {
			offset += ms;
		},
		restore: () => {
			Date.now = real;
		},
	};
}

export const pause = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));
