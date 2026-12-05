import type { Spool } from "./spool.ts";

export type Cause = "usage_limit" | "refused_model" | "login" | "provider_down" | "other";

export type Classified = { readonly cause: Cause; readonly resumeAt?: number };

export type Outage = {
	readonly cause: Cause;
	readonly startedAt: number;
	readonly resumeAt: number | null;
	readonly notified: boolean;
	readonly closed: boolean;
};

const OUTAGE_KEY = "outage";
const CAUSES: readonly Cause[] = ["usage_limit", "refused_model", "login", "provider_down", "other"];

const USAGE_LIMIT = /usage[ _]limit|usage_not_included|rate_limit_exceeded|hit your/i;
const REFUSED_MODEL = /model is not supported|model_not_found|model .{0,80}(does not exist|not available)/i;
const LOGIN = /\b401\b|unauthori[sz]ed|not logged in|no credentials?|no api key|missing (api key|credentials?)|expired|invalid (token|credentials?|api key)|re-?login|sign in again/i;
const PROVIDER_DOWN = /\b5\d\d\b|ECONN\w+|ENOTFOUND|ETIMEDOUT|EAI_AGAIN|fetch failed|network|socket|timed? ?out|overloaded|unavailable|bad gateway/i;
const RETRY_IN = /try again in\s*~?\s*(\d+(?:\.\d+)?)\s*(min|hour|hr)/i;

function resumeFrom(text: string, now: number): number | undefined {
	const match = RETRY_IN.exec(text);
	if (match === null) return undefined;
	const amount = Number(match[1]);
	const unit = (match[2] as string).toLowerCase() === "min" ? 60_000 : 3_600_000;
	return now + Math.ceil(amount * unit);
}

export function classify(reason: string, detail: string, now: number): Classified {
	if (USAGE_LIMIT.test(detail)) {
		const resumeAt = resumeFrom(detail, now);
		return resumeAt === undefined ? { cause: "usage_limit" } : { cause: "usage_limit", resumeAt };
	}
	if (REFUSED_MODEL.test(detail)) return { cause: "refused_model" };
	if (LOGIN.test(detail)) return { cause: "login" };
	if (PROVIDER_DOWN.test(detail)) return { cause: "provider_down" };
	if (reason === "no_model") return { cause: "refused_model" };
	return { cause: "other" };
}

export function observe(current: Outage | undefined, found: Classified, now: number): Outage {
	const resumeAt = found.resumeAt ?? null;
	if (current === undefined || current.closed) return { cause: found.cause, startedAt: now, resumeAt, notified: false, closed: false };
	return { ...current, cause: found.cause, resumeAt };
}

export function readOutage(spool: Pick<Spool, "meta">): Outage | undefined {
	const raw = spool.meta(OUTAGE_KEY);
	if (raw === undefined) return undefined;
	try {
		const value = JSON.parse(raw) as Partial<Outage>;
		if (!CAUSES.includes(value.cause as Cause) || typeof value.startedAt !== "number") return undefined;
		return {
			cause: value.cause as Cause,
			startedAt: value.startedAt,
			resumeAt: typeof value.resumeAt === "number" ? value.resumeAt : null,
			notified: value.notified === true,
			closed: value.closed === true,
		};
	} catch {
		return undefined;
	}
}

export function writeOutage(spool: Spool, outage: Outage): void {
	spool.setMeta(OUTAGE_KEY, JSON.stringify(outage));
}

export function clearOutage(spool: Spool): void {
	spool.deleteMeta(OUTAGE_KEY);
}

export function heldUntil(outage: Outage | undefined, now: number): number | undefined {
	if (outage === undefined || outage.closed || outage.cause !== "usage_limit" || outage.resumeAt === null) return undefined;
	return outage.resumeAt > now ? outage.resumeAt : undefined;
}

export function localTime(at: number, now: number): string {
	const date = new Date(at);
	const clock = date.toLocaleTimeString("vi-VN", { hour: "2-digit", minute: "2-digit", hourCycle: "h23" });
	if (date.toDateString() === new Date(now).toDateString()) return clock;
	return `${clock} ngày ${date.toLocaleDateString("vi-VN")}`;
}

export function noticeId(outage: Outage): string {
	return `outage-${outage.startedAt}`;
}

export function backId(outage: Outage): string {
	return `outage-back-${outage.startedAt}`;
}

export function noticeLine(outage: Outage, now: number): string {
	switch (outage.cause) {
		case "usage_limit":
			return outage.resumeAt === null
				? "wd tạm thời không trả lời được: gói ChatGPT đã hết lượt dùng và chưa rõ khi nào dùng lại được."
				: `wd tạm thời không trả lời được: gói ChatGPT đã hết lượt dùng. Dự kiến trả lời lại lúc ${localTime(outage.resumeAt, now)}.`;
		case "refused_model":
			return "wd không trả lời được: nhà cung cấp từ chối mô hình đang cấu hình. Cần đổi WD_MODEL sang mô hình tài khoản được dùng.";
		case "login":
			return "wd không trả lời được: đăng nhập mô hình bị thiếu hoặc đã hết hạn. Chạy `wd login` để đăng nhập lại.";
		case "provider_down":
			return "wd không trả lời được: không kết nối được tới nhà cung cấp mô hình. wd sẽ thử lại ở lượt sau.";
		case "other":
			return "wd không trả lời được vì một lỗi mô hình chưa rõ nguyên nhân. Xem log của wd.";
	}
}

export const BACK_LINE = "wd đã trả lời lại được.";
