import type { Credential } from "../../src/auth.ts";

export const TOKEN_URL = "https://auth.openai.com/oauth/token";
export const ACCOUNT_ID = "acct-synthetic";
const REFUSED_HOSTS = new Set(["auth.openai.com", "api.openai.com", "chatgpt.com"]);

export type StubCall = {
	readonly grant: string | null;
	readonly code: string | null;
	readonly refreshToken: string | null;
};

export function syntheticAccess(label: string): string {
	const part = (value: object) => Buffer.from(JSON.stringify(value)).toString("base64").replace(/=+$/, "");
	return `${part({ alg: "none" })}.${part({ "https://api.openai.com/auth": { chatgpt_account_id: ACCOUNT_ID }, label })}.synthetic`;
}

export const LOGGED_IN = { access: syntheticAccess("login"), refresh: "synthetic-refresh-login" };
export const REFRESHED = { access: syntheticAccess("refreshed"), refresh: "synthetic-refresh-rotated" };

export function syntheticCredential(label: string, expires: number): Credential {
	return { type: "oauth", access: syntheticAccess(label), refresh: `synthetic-refresh-${label}`, expires, accountId: ACCOUNT_ID };
}

export function installOpenAiAuthStub(record: (call: StubCall) => void): () => void {
	const original = globalThis.fetch;
	globalThis.fetch = async (input, init) => {
		const url = new URL(input instanceof Request ? input.url : String(input));
		if (url.href === TOKEN_URL) {
			const form = new URLSearchParams(String(init?.body ?? ""));
			const grant = form.get("grant_type");
			record({ grant, code: form.get("code"), refreshToken: form.get("refresh_token") });
			const issued = grant === "refresh_token" ? REFRESHED : grant === "authorization_code" ? LOGGED_IN : undefined;
			if (issued === undefined) return Response.json({ error: "unsupported_grant_type" }, { status: 400 });
			return Response.json({ access_token: issued.access, refresh_token: issued.refresh, expires_in: 3600 });
		}
		if (REFUSED_HOSTS.has(url.hostname)) throw new Error(`the test refused a network call to ${url.hostname}`);
		return original(input, init);
	};
	return () => {
		globalThis.fetch = original;
	};
}
