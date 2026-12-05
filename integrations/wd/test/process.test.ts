import assert from "node:assert/strict";
import { existsSync, mkdtempSync, symlinkSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { findRepoRoot } from "../src/config.ts";
import {
	API_KEY,
	envFile,
	fakeTelegram,
	kill,
	message,
	OWNER,
	PACKAGE_DIR,
	piSubmissions,
	type SendReply,
	spawnTs,
	spawnWd,
	tempHome,
	TOKEN,
	until,
	type WdChild,
	withSpool,
} from "./support.ts";

const MAIN = join(PACKAGE_DIR, "src", "main.ts");
const FULL = [`WD_TELEGRAM_TOKEN=${TOKEN}`, `WD_OWNER_CHAT_ID=${OWNER}`, `OPENAI_API_KEY=${API_KEY}`];

async function stopped(wd: WdChild): Promise<number | null> {
	wd.child.kill("SIGTERM");
	return wd.exited;
}

test("a kill after the submit and before the offset write, then a restart, leaves one submission for the update", async () => {
	const home = tempHome();
	const telegram = await fakeTelegram([message(5, OWNER, "một lần thôi")]);
	try {
		const first = spawnWd(home, telegram.api, "block");
		await until(() => first.stdout.includes("model-called"), "the first model call");
		const before = withSpool(home, (spool) => spool.get("tg-5"));
		assert.equal(before?.status, "running");
		await kill(first);
		withSpool(home, (spool) => spool.setMeta("telegram_offset", "5"));

		const second = spawnWd(home, telegram.api, "reply", "đã nhận");
		await until(() => telegram.texts().length === 1, "the reply after restart", 20000);
		await until(() => telegram.polls.filter((offset) => offset === 5).length >= 1, "the replayed poll");
		await until(() => telegram.polls.includes(6), "the offset to move past the replayed update");
		assert.equal(await stopped(second), 0);
		const after = withSpool(home, (spool) => spool.get("tg-5"));
		assert.equal(after?.status, "done");
		assert.equal(after?.submissionId, before?.submissionId);
		assert.deepEqual(telegram.texts(), ["đã nhận"]);
	} finally {
		await telegram.close();
	}
	const submissions = await piSubmissions(home);
	assert.deepEqual(
		submissions.map((submission) => submission.requestId),
		["tg-5#1"],
	);
});

test("two processes inserting the same keys into an existing spool at once leave exactly one row per key", async () => {
	const home = tempHome();
	const path = join(home, "spool.db");
	withSpool(home, () => {});
	const startAt = String(Date.now() + 700);
	const writers = [0, 1].map(() =>
		spawnTs(join(PACKAGE_DIR, "test", "fixtures", "spool-writer.ts"), [path, "400", startAt], {}),
	);
	const codes = await Promise.all(writers.map((writer) => writer.exited));
	assert.deepEqual(codes, [0, 0], writers.flatMap((writer) => writer.stderr).join("\n"));
	const inserted = writers.map((writer) => Number(writer.stdout.find((line) => line.startsWith("inserted"))?.split(" ")[1]));
	assert.equal(inserted[0]! + inserted[1]!, 400);
	const rows = withSpool(home, (spool) => spool.runnable());
	assert.equal(rows.length, 400);
	assert.equal(new Set(rows.map((row) => row.key)).size, 400);
});

test("two processes opening a spool file that does not exist yet at the same instant both insert and leave one row per key", async () => {
	const home = tempHome();
	const path = join(home, "spool.db");
	assert.ok(!existsSync(path));
	const startAt = String(Date.now() + 700);
	const writers = [0, 1].map(() =>
		spawnTs(join(PACKAGE_DIR, "test", "fixtures", "spool-writer.ts"), [path, "200", startAt], {}),
	);
	const codes = await Promise.all(writers.map((writer) => writer.exited));
	assert.deepEqual(codes, [0, 0], writers.flatMap((writer) => writer.stderr).join("\n"));
	const inserted = writers.map((writer) => Number(writer.stdout.find((line) => line.startsWith("inserted"))?.split(" ")[1]));
	assert.equal(inserted[0]! + inserted[1]!, 200);
	const rows = withSpool(home, (spool) => spool.runnable());
	assert.equal(rows.length, 200);
	assert.equal(new Set(rows.map((row) => row.key)).size, 200);
});

test("a kill after a Telegram send and before its outbox write repeats at most that one part", async () => {
	const home = tempHome();
	const answer = "a".repeat(4096) + "b".repeat(4096) + "c".repeat(1808);
	let holdSecond = true;
	const onSend = (_text: string, index: number): SendReply => (holdSecond && index === 1 ? "hold" : "ok");
	const telegram = await fakeTelegram([message(1, OWNER, "viết dài")], { onSend });
	try {
		const first = spawnWd(home, telegram.api, "reply", answer);
		await until(() => telegram.texts().length === 2, "Telegram to receive the second part");
		await kill(first);
		holdSecond = false;
		assert.deepEqual(
			withSpool(home, (spool) => {
				const row = spool.get("tg-1");
				return [row?.delivered, [0, 1, 2].map((index) => spool.hasPart(row?.submissionId ?? "", index))];
			}),
			[0, [true, false, false]],
		);

		const second = spawnWd(home, telegram.api, "reply", "không được gọi");
		await until(() => withSpool(home, (spool) => spool.get("tg-1")?.delivered) === 1, "redelivery to finish", 20000);
		assert.equal(await stopped(second), 0);
		assert.ok(second.stdout.includes("model-calls 0"));
		const texts = telegram.texts();
		assert.deepEqual(
			texts.map((text) => text[0]),
			["a", "b", "b", "c"],
		);
		const counts = new Map<string, number>();
		for (const text of texts) counts.set(text, (counts.get(text) ?? 0) + 1);
		assert.deepEqual([...counts.values()].filter((count) => count > 1), [2]);
	} finally {
		await telegram.close();
	}
});

test("the part repeated after a crash between send and outbox write is logged as a possible duplicate", async () => {
	const home = tempHome();
	const answer = "a".repeat(4096) + "b".repeat(10);
	let holdSecond = true;
	const telegram = await fakeTelegram([message(1, OWNER, "viết dài")], {
		onSend: (_text, index) => (holdSecond && index === 1 ? "hold" : "ok"),
	});
	try {
		const first = spawnWd(home, telegram.api, "reply", answer);
		await until(() => telegram.texts().length === 2, "Telegram to receive the second part");
		await kill(first);
		holdSecond = false;
		const second = spawnWd(home, telegram.api, "reply", "");
		await until(() => withSpool(home, (spool) => spool.get("tg-1")?.delivered) === 1, "redelivery", 20000);
		await stopped(second);
		assert.ok(
			second.stderr.some((line) => /duplicate/i.test(line) && line.includes("tg-1")),
			`stderr: ${second.stderr.join(" | ")}`,
		);
	} finally {
		await telegram.close();
	}
});

for (const missing of ["WD_TELEGRAM_TOKEN", "WD_OWNER_CHAT_ID"]) {
	test(`main exits non-zero naming a missing ${missing} and printing no secret value`, async () => {
		const run = spawnTs(MAIN, [], {
			WD_ENV_FILE: envFile(FULL.filter((line) => !line.startsWith(`${missing}=`))),
			WD_HOME: tempHome(),
			WD_TELEGRAM_API: "http://127.0.0.1:9",
		});
		const code = await run.exited;
		assert.notEqual(code, 0);
		const output = [...run.stdout, ...run.stderr].join("\n");
		assert.match(output, new RegExp(`\\b${missing}\\b`));
		for (const value of [TOKEN, OWNER, API_KEY]) assert.ok(!output.includes(value), `output leaks a value: ${output}`);
	});
}

test("main exits non-zero naming WD_ENV_FILE when it is unset or unreadable", async () => {
	for (const envPath of [undefined, join(tempHome(), "absent.env")]) {
		const run = spawnTs(MAIN, [], envPath === undefined ? {} : { WD_ENV_FILE: envPath });
		assert.notEqual(await run.exited, 0);
		assert.match(run.stderr.join("\n"), /WD_ENV_FILE/);
	}
});

test("main refuses an env file inside the repository, also through a symlink from outside", async () => {
	const repo = findRepoRoot(PACKAGE_DIR);
	assert.ok(repo !== undefined, "the test runs inside the repository");
	const link = join(mkdtempSync(join(tmpdir(), "wd-link-")), "wd.env");
	symlinkSync(join(PACKAGE_DIR, "package.json"), link);
	for (const envPath of [join(PACKAGE_DIR, "test", "absent.env"), link]) {
		const run = spawnTs(MAIN, [], { WD_ENV_FILE: envPath, WD_HOME: tempHome() });
		assert.notEqual(await run.exited, 0);
		assert.match(run.stderr.join("\n"), /must not be inside the repository/);
	}
});

test("main's own log lines carry no token, chat id or API key, even when Telegram echoes them", async () => {
	const home = tempHome();
	const telegram = await fakeTelegram([], { pollError: `Conflict: bot${TOKEN} chat ${OWNER} key ${API_KEY}` });
	try {
		const run = spawnTs(MAIN, [], { WD_ENV_FILE: envFile(FULL), WD_HOME: home, WD_MODEL: "openai/gpt-6-astra", WD_TELEGRAM_API: telegram.api });
		await until(() => run.stderr.some((line) => line.includes("telegram poll error")), "a poll error line", 20000);
		await until(() => run.stderr.some((line) => line.includes("wd started")), "the start line");
		run.child.kill("SIGTERM");
		assert.equal(await run.exited, 0);
		const lines = [...run.stdout, ...run.stderr];
		assert.ok(lines.some((line) => line.includes("wd stopped")));
		for (const line of lines) {
			for (const secret of [TOKEN, OWNER, API_KEY]) assert.ok(!line.includes(secret), `line leaks a secret: ${line}`);
		}
	} finally {
		await telegram.close();
	}
});

test("wd's log lines carry no token, chat id or API key across a failed run and a dead send", async () => {
	const home = tempHome();
	const telegram = await fakeTelegram([message(1, OWNER, "chào")], {
		onSend: () => "fail",
		sendError: `Bad Request: chat ${OWNER} not found for bot${TOKEN}, key ${API_KEY}`,
	});
	try {
		withSpool(home, (spool) =>
			spool.insert({ key: "board-1", source: "board", text: "leak", deliver: false, conversation: "ops" }),
		);
		const wd = spawnWd(home, telegram.api, "reply", "trả lời");
		await until(() => wd.stderr.some((line) => line.includes("outbox dead")), "the dead send line", 20000);
		await until(() => withSpool(home, (spool) => spool.get("board-1")?.status) === "failed", "the board run to fail", 20000);
		assert.equal(await stopped(wd), 0);
		const lines = [...wd.stdout, ...wd.stderr];
		assert.ok(lines.some((line) => line.includes("run failed: row board-1")), lines.join("\n"));
		assert.ok(lines.some((line) => line.includes("Bad Request: chat [redacted]")), lines.join("\n"));
		for (const line of lines) {
			for (const secret of [TOKEN, OWNER, API_KEY]) assert.ok(!line.includes(secret), `line leaks a secret: ${line}`);
		}
	} finally {
		await telegram.close();
	}
});
