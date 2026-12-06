import type { Models } from "@earendil-works/pi-ai/models";
import type { SubmissionId } from "@earendil-works/pi-durable";
import { mkdirSync } from "node:fs";
import { join } from "node:path";
import { createBoard } from "./board.ts";
import { Children, childIdOf, childLane, MAX_WORKING } from "./children.ts";
import type { Config } from "./config.ts";
import { answerText, context, openWdHarness, type WdHarness } from "./harness.ts";
import { acquireLock } from "./lock.ts";
import { describeError, type Logger } from "./log.ts";
import { BACK_LINE, backId, classify, clearOutage, heldUntil, localTime, noticeId, noticeLine, observe, type Outage, readOutage, writeOutage } from "./outage.ts";
import { Memory } from "./memory.ts";
import { LATE_MS, type Routine, Schedule, TIDY_NAME, TIDY_THRESHOLD } from "./schedule.ts";
import { type Conversation, type Lane, type NewSpoolRow, Spool, type SpoolRow } from "./spool.ts";
import { createTelegram, inboundRow, splitParts } from "./telegram.ts";

export const MAX_SEND_TRIES = 5;

const SILENCE = "[im lặng]";

function scheduleRow(key: string, conversation: Conversation, header: string, note: string): NewSpoolRow {
	return { key, source: "schedule", text: `${header}\n${note}`, deliver: conversation === "owner", conversation };
}

const TASK_HEADER = /về task (\S+):$/;

export function lateChat(row: SpoolRow): Record<string, unknown> | undefined {
	const answer = (row.result ?? "").trim();
	if (answer === "") return undefined;
	const task = TASK_HEADER.exec(row.text.split("\n", 1)[0] ?? "")?.[1];
	return { text: answer, ...(task === undefined ? {} : { task }), request_id: `late-${row.key}` };
}

export type Timing = {
	readonly drainMs: number;
	readonly pollSeconds: number;
	readonly retryDelayMs: number;
	readonly typingMs: number;
};

export const DEFAULT_TIMING: Timing = { drainMs: 250, pollSeconds: 30, retryDelayMs: 2000, typingMs: 4000 };

export type Wd = {
	readonly closed: Promise<void>;
	stop(): Promise<void>;
};

export type WdDeps = {
	readonly config: Config;
	readonly models: Models;
	readonly log: Logger;
	readonly hide?: (secret: string) => void;
	readonly fetch?: typeof fetch;
	readonly timing?: Partial<Timing>;
};

function sleep(ms: number, signal: AbortSignal): Promise<void> {
	return new Promise((resolve) => {
		if (signal.aborted) return resolve();
		const timer = setTimeout(done, ms);
		function done() {
			clearTimeout(timer);
			signal.removeEventListener("abort", done);
			resolve();
		}
		signal.addEventListener("abort", done);
	});
}

export async function startWd(deps: WdDeps): Promise<Wd> {
	const { config, log } = deps;
	const timing = { ...DEFAULT_TIMING, ...deps.timing };
	mkdirSync(config.home, { recursive: true, mode: 0o700 });
	const release = acquireLock(join(config.home, "wd.lock"));
	const spool = Spool.open(join(config.home, "spool.db"));
	const schedule = Schedule.open(join(config.home, "spool.db"));
	const children = Children.open(join(config.home, "spool.db"));
	const startedAt = Date.now();
	const memory = new Memory(config.home, spool);
	schedule.settle(startedAt);
	schedule.seedLook(startedAt, spool);
	schedule.seedTidy(startedAt, spool);
	const board = config.board === undefined ? undefined : createBoard(config.board, deps.hide === undefined ? {} : { onToken: deps.hide });
	const telegram = createTelegram({
		token: config.telegramToken,
		api: config.telegramApi,
		...(deps.fetch === undefined ? {} : { fetch: deps.fetch }),
	});
	const stopping = new AbortController();
	const signal = stopping.signal;
	let resolveClosed!: () => void;
	const closed = new Promise<void>((resolve) => {
		resolveClosed = resolve;
	});
	let failure: unknown;
	const fail = (error: unknown) => {
		if (failure !== undefined) return;
		failure = error;
		log(`wd stopping: ${describeError(error)}`);
		stopping.abort();
	};
	let wdHarness: WdHarness;
	try {
		wdHarness = await openWdHarness({
			home: config.home,
			model: config.model,
			models: deps.models,
			spool,
			schedule,
			memory,
			children,
			...(board === undefined ? {} : { board }),
			onFailure: fail,
			onReport: (kind) => log(`pi-durable report: ${kind}`),
		});
	} catch (error) {
		children.close();
		schedule.close();
		spool.close();
		release();
		throw error;
	}
	const conversationOf = async (lane: Lane) => {
		if (lane === "owner") return wdHarness.owner;
		if (lane === "ops") return wdHarness.ops;
		const child = children.get(childIdOf(lane) ?? 0);
		if (child === undefined) throw new Error(`no child behind lane ${lane}`);
		return wdHarness.childConversation(child);
	};

	let wake = () => {};
	const inflight = new Set<string>();
	const background = new Set<Promise<void>>();
	let deliveries: Promise<void> = Promise.resolve();

	let typingRuns = 0;
	let typingTimer: ReturnType<typeof setInterval> | undefined;
	const pingTyping = () => {
		telegram.sendTyping(config.ownerChatId).catch(() => {});
	};
	const typingStart = () => {
		typingRuns += 1;
		if (typingTimer === undefined) {
			pingTyping();
			typingTimer = setInterval(pingTyping, timing.typingMs);
		}
	};
	const typingStop = () => {
		typingRuns -= 1;
		if (typingRuns === 0 && typingTimer !== undefined) {
			clearInterval(typingTimer);
			typingTimer = undefined;
		}
	};

	const sendWithRetry = async (text: string): Promise<boolean> => {
		for (let attempt = 1; attempt <= MAX_SEND_TRIES; attempt++) {
			try {
				await telegram.sendMessage(config.ownerChatId, text);
				return true;
			} catch (error) {
				if (attempt === MAX_SEND_TRIES) log(`telegram send failed ${MAX_SEND_TRIES} times: ${describeError(error)}`);
				else await sleep(timing.retryDelayMs, signal);
				if (signal.aborted) return false;
			}
		}
		return false;
	};

	const deliver = async (row: SpoolRow): Promise<void> => {
		const submissionId = row.submissionId;
		if (!row.deliver || submissionId === null || row.result === null) return;
		if ((row.source === "schedule" || row.source === "child") && [SILENCE, ""].includes(row.result.trim())) {
			spool.setDelivered(row.seq, 1);
			return;
		}
		const parts = splitParts(row.result);
		for (const [index, part] of parts.entries()) {
			if (spool.hasPart(submissionId, index)) continue;
			if (signal.aborted) return;
			if (spool.markSending(submissionId, index)) {
				log(`possible duplicate: row ${row.key} submission ${submissionId} part ${index} resent after an unrecorded send`);
			}
			if (!(await sendWithRetry(part))) {
				if (!signal.aborted) {
					spool.setDelivered(row.seq, 2);
					log(`outbox dead: row ${row.key} part ${index} after ${MAX_SEND_TRIES} tries`);
				}
				return;
			}
			spool.recordPart(submissionId, index);
		}
		spool.setDelivered(row.seq, 1);
	};

	const queueNotice = (id: string, text: string, onSent: () => void) => {
		deliveries = deliveries
			.then(async () => {
				if (signal.aborted) return;
				if (!spool.hasPart(id, 0)) {
					spool.markSending(id, 0);
					if (!(await sendWithRetry(text))) return;
					spool.recordPart(id, 0);
				}
				onSent();
			})
			.catch((error) => log(`notice error: ${describeError(error)}`));
	};

	const queueOutageNotice = (outage: Outage) => {
		queueNotice(noticeId(outage), noticeLine(outage, Date.now()), () => {
			const current = readOutage(spool);
			if (current !== undefined && current.startedAt === outage.startedAt) writeOutage(spool, { ...current, notified: true });
		});
	};

	const queueBack = (outage: Outage) => {
		queueNotice(backId(outage), BACK_LINE, () => {
			const current = readOutage(spool);
			if (current !== undefined && current.closed && current.startedAt === outage.startedAt) clearOutage(spool);
		});
	};

	const recordOutage = (found: ReturnType<typeof classify>) => {
		const current = readOutage(spool);
		if (current?.closed) queueBack(current);
		const next = observe(current, found, Date.now());
		writeOutage(spool, next);
		if (current === undefined || current.closed) {
			log(`outage opened: ${next.cause}`);
			queueOutageNotice(next);
		}
	};

	const closeOutage = () => {
		const open = readOutage(spool);
		if (open === undefined || open.closed) return;
		const closed = { ...open, closed: true };
		writeOutage(spool, closed);
		log(`outage closed: ${open.cause}`);
		queueBack(closed);
	};

	const queueDelivery = (row: SpoolRow) => {
		deliveries = deliveries.then(() => deliver(row)).catch((error) => log(`delivery error: ${describeError(error)}`));
	};

	let lateRunning = false;
	const postLate = async (): Promise<void> => {
		if (board === undefined || lateRunning) return;
		lateRunning = true;
		try {
			for (const row of spool.latePending(MAX_SEND_TRIES)) {
				if (signal.aborted) return;
				const chat = lateChat(row);
				if (chat !== undefined) {
					try {
						await board("POST", "/chat", chat);
					} catch (error) {
						spool.countLateTry(row.key);
						log(`late board answer failed: row ${row.key}: ${describeError(error)}`);
						continue;
					}
				}
				spool.markLatePosted(row.key);
			}
		} finally {
			lateRunning = false;
		}
	};

	const endChild = (row: SpoolRow, outcome: { readonly text: string } | { readonly failure: string }) => {
		const id = childIdOf(row.conversation);
		const child = id === undefined ? undefined : children.get(id);
		if (child === undefined || child.status !== "working" || child.stopRequested) return;
		const now = Date.now();
		const reportRow = (key: string, text: string): NewSpoolRow => ({
			key,
			source: "child",
			text,
			deliver: child.parent === "owner",
			conversation: child.parent,
		});
		if ("failure" in outcome) {
			spool.insert(reportRow(`child-${child.id}-failed`, `[con ${child.id} lỗi: ${outcome.failure}]`));
			children.finish(child.id, "failed", outcome.failure, now);
			for (const other of spool.runnable()) {
				if (other.conversation === row.conversation && other.seq !== row.seq) spool.finish(other.seq, "failed", "child failed");
			}
			return;
		}
		const quiet = outcome.text === SILENCE;
		if (!quiet) {
			const body = outcome.text === "" ? "(trống)" : outcome.text;
			spool.insert(reportRow(`child-${child.id}-report-${row.seq}`, `[con ${child.id} xong]\n${body}`));
		}
		const idle = !spool.runnable().some((other) => other.conversation === row.conversation && other.seq !== row.seq);
		if (idle) children.finish(child.id, "done", outcome.text, now);
		else if (!quiet) children.setAnswer(child.id, outcome.text);
	};

	const settle = async (row: SpoolRow, conv: Awaited<ReturnType<typeof conversationOf>>, submissionId: string) => {
		const submission = await wdHarness.harness.submission(Number(submissionId) as SubmissionId, context);
		if (submission === undefined) throw new Error("submission vanished");
		const settled = await submission.wait(context);
		if (settled.status === "done") {
			closeOutage();
			const text = await answerText(conv, settled);
			endChild(row, { text });
			spool.finish(row.seq, "done", text);
			const done = spool.get(row.key);
			if (done !== undefined) queueDelivery(done);
			track(postLate());
		} else {
			if (settled.reason === "model_error" || settled.reason === "no_model") {
				const found = classify(settled.reason, typeof settled.detail === "string" ? settled.detail : "", Date.now());
				recordOutage(found);
				if (found.cause === "usage_limit" && found.resumeAt !== undefined) {
					spool.hold(row.seq);
					log(`run held: row ${row.key} until ${new Date(found.resumeAt).toISOString()}`);
					return;
				}
			}
			endChild(row, { failure: settled.reason });
			spool.finish(row.seq, "failed", settled.reason);
			log(`run failed: row ${row.key} reason ${settled.reason}`);
		}
	};

	const track = (work: Promise<void>) => {
		const task: Promise<void> = work
			.catch((error) => log(`late board answer error: ${describeError(error)}`))
			.finally(() => background.delete(task));
		background.add(task);
	};

	const applyStops = () => {
		const now = Date.now();
		for (const child of children.stopRequested()) {
			children.markStopped(child.id, now);
			const lane = childLane(child.id);
			for (const row of spool.runnable()) {
				if (row.conversation === lane) spool.finish(row.seq, "failed", "stopped");
			}
			if (child.conversationId !== null) {
				track(wdHarness.childConversation(child).then((conversation) => conversation.abort(context)));
			}
		}
	};

	const routinePending = (name: string): boolean => {
		const prefix = `routine-${name}-`;
		return spool.runnable().some((row) => row.key.startsWith(prefix) && /^[0-9]+$/.test(row.key.slice(prefix.length)));
	};

	const startRoutineChild = (routine: Routine, header: string, now: number) => {
		const skipMark = `child-skip:${routine.name}`;
		if (children.working().some((child) => child.routine === routine.name)) {
			schedule.advance(routine.name, now);
			return;
		}
		const started = children.startChild(
			{ startKey: `routine-${routine.name}-${routine.nextAt}`, parent: routine.conversation, brief: `${header}\n${routine.note}`, routine: routine.name },
			now,
		);
		schedule.advance(routine.name, now, started.ok);
		if (started.ok) {
			spool.deleteMeta(skipMark);
			return;
		}
		if (spool.meta(skipMark) !== undefined) return;
		spool.setMeta(skipMark, String(now));
		spool.insert({
			key: `routine-${routine.name}-skip-${routine.nextAt}`,
			source: "schedule",
			text: `[lịch: routine ${routine.name} bỏ qua: đã đủ ${MAX_WORKING} con]`,
			deliver: routine.conversation === "owner",
			conversation: routine.conversation,
		});
	};

	const fireDue = () => {
		const now = Date.now();
		const due = schedule.due(now);
		for (const wake of due.wakes) {
			const header = `[lịch: wake ${wake.id}, hẹn ${localTime(wake.dueAt, now)}, đặt bởi ${wake.setBy}]`;
			spool.insert(scheduleRow(`wake-${wake.id}`, wake.conversation, header, wake.note));
			schedule.markFired(wake.id, now);
		}
		for (const routine of due.routines) {
			if (now - routine.nextAt > LATE_MS || routinePending(routine.name)) {
				schedule.advance(routine.name, now);
				continue;
			}
			if (routine.name === TIDY_NAME && memory.changes() < TIDY_THRESHOLD) {
				schedule.advance(routine.name, now);
				continue;
			}
			const header = `[lịch: routine ${routine.name}, hẹn ${localTime(routine.nextAt, now)}]`;
			if (routine.child) {
				startRoutineChild(routine, header, now);
				continue;
			}
			spool.insert(scheduleRow(`routine-${routine.name}-${routine.nextAt}`, routine.conversation, header, routine.note));
			schedule.advance(routine.name, now, true);
			if (routine.name === TIDY_NAME) memory.resetChanges();
		}
	};

	const laneBusy = (row: SpoolRow): boolean =>
		spool.runnable().some((other) => other.conversation === row.conversation && other.key !== row.key && inflight.has(other.key));

	const drain = async () => {
		fireDue();
		applyStops();
		track(postLate());
		if (heldUntil(readOutage(spool), Date.now()) !== undefined) return;
		for (const row of spool.runnable()) {
			if (signal.aborted) return;
			if (inflight.has(row.key)) continue;
			if (childIdOf(row.conversation) !== undefined && laneBusy(row)) continue;
			inflight.add(row.key);
			const typing = row.deliver && row.source !== "schedule" && row.source !== "child";
			try {
				const conv = await conversationOf(row.conversation);
				if (typing) typingStart();
				const submission = await conv.submit(
					{ type: "input", content: row.text, requestId: `${row.key}#${row.attempt}` },
					context,
				);
				spool.markRunning(row.seq, String(submission.id));
				const task = settle(row, conv, String(submission.id))
					.catch((error) => {
						if (!signal.aborted) log(`run wait error: row ${row.key}: ${describeError(error)}`);
					})
					.finally(() => {
						inflight.delete(row.key);
						if (typing) typingStop();
						background.delete(task);
					});
				background.add(task);
			} catch (error) {
				inflight.delete(row.key);
				if (typing) typingStop();
				if (!signal.aborted) log(`submit error: row ${row.key}: ${describeError(error)}`);
				return;
			}
		}
	};

	const drainLoop = async () => {
		while (!signal.aborted) {
			await drain();
			await new Promise<void>((resolve) => {
				wake = resolve;
				void sleep(timing.drainMs, signal).then(resolve);
			});
		}
	};

	const pollLoop = async () => {
		while (!signal.aborted) {
			try {
				const updates = await telegram.getUpdates(spool.offset(), timing.pollSeconds, signal);
				for (const update of updates) {
					const row = inboundRow(update, config.ownerChatId);
					if (row !== undefined) spool.insert(row);
					spool.advanceOffset(update.update_id + 1);
				}
				if (updates.length > 0) wake();
			} catch (error) {
				if (signal.aborted) return;
				log(`telegram poll error: ${describeError(error)}`);
				await sleep(timing.retryDelayMs, signal);
			}
		}
	};

	for (const row of spool.undelivered()) queueDelivery(row);
	const open = readOutage(spool);
	if (open !== undefined && !open.notified) queueOutageNotice(open);
	if (open?.closed) queueBack(open);
	const loops = [drainLoop(), pollLoop()];

	void Promise.all(loops).then(async () => {
		await Promise.allSettled([...background]);
		await deliveries;
		if (typingTimer !== undefined) clearInterval(typingTimer);
		await wdHarness.close().catch(() => {});
		spool.close();
		children.close();
		schedule.close();
		release();
		resolveClosed();
	});

	return {
		closed,
		stop: async () => {
			stopping.abort();
			await closed;
		},
	};
}
