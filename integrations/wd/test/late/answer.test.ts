import assert from "node:assert/strict";
import { mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { runSubmit } from "../../src/agent.ts";
import { Spool } from "../../src/spool.ts";
import { BOARD_TOKEN, type FakeBoard, fakeBoard, missingTokenFile } from "../board/fake.ts";
import { API_KEY, envFile, fakeTelegram, type FakeTelegram, OWNER, PACKAGE_DIR, spawnTs, TOKEN, tempHome, until, type WdChild, withSpool } from "../support.ts";

const HELD_UNIT = join(PACKAGE_DIR, "test", "agent", "fixtures", "held-unit.ts");
const BOARD_TEXT = "Anh Thành nhắn trong trang Chat của board, về task WD-7:\nNO_ASK\nlàm xong chưa";
const SETTLE_MS = 400;

type Unit = {
	readonly home: string;
	readonly release: string;
	readonly board: FakeBoard;
	readonly telegram: FakeTelegram;
	daemon: WdChild;
	start(): Promise<void>;
	stopDaemon(): Promise<void>;
	open(): void;
	chats(): Record<string, unknown>[];
	close(): Promise<void>;
};

async function heldUnit(reply: string): Promise<Unit> {
	const home = tempHome();
	const release = join(mkdtempSync(join(tmpdir(), "wd-late-")), "release");
	const board = await fakeBoard();
	const telegram = await fakeTelegram([]);
	const env = envFile([`WD_TELEGRAM_TOKEN=${TOKEN}`, `WD_OWNER_CHAT_ID=${OWNER}`, `OPENAI_API_KEY=${API_KEY}`]);
	const spawnDaemon = () =>
		spawnTs(HELD_UNIT, [], {
			WD_ENV_FILE: env,
			WD_HOME: home,
			WD_TELEGRAM_API: telegram.api,
			WD_TEST_RELEASE: release,
			WD_TEST_REPLY: reply,
			TASKBOARD_URL: board.url,
			TASKBOARD_TOKEN: BOARD_TOKEN,
			TASKBOARD_TOKEN_FILE: missingTokenFile(),
		});
	const unit: Unit = {
		home,
		release,
		board,
		telegram,
		daemon: spawnDaemon(),
		start: async () => {
			unit.daemon = spawnDaemon();
			await until(() => unit.daemon.stdout.includes("started"), "the restarted daemon");
		},
		stopDaemon: async () => {
			const { child, exited } = unit.daemon;
			if (child.exitCode === null && child.signalCode === null) {
				const force = setTimeout(() => child.kill("SIGKILL"), 10_000);
				child.kill("SIGTERM");
				await exited;
				clearTimeout(force);
			}
		},
		open: () => writeFileSync(release, ""),
		chats: () =>
			board.seen
				.filter((seen) => seen.method === "POST" && seen.url === "/api/v1/chat")
				.map((seen) => JSON.parse(seen.body) as Record<string, unknown>),
		close: async () => {
			unit.open();
			await unit.stopDaemon();
			await board.close();
			await telegram.close();
		},
	};
	await until(() => unit.daemon.stdout.includes("started"), "the daemon");
	return unit;
}

const cli = (home: string, waitSecs: string) => ({ env: { WD_HOME: home, WD_AGENT_WAIT_SECS: waitSecs }, pollMs: 20 });

const submit = (unit: Unit, key: string, source: "board" | "main", waitSecs: string, text = BOARD_TEXT) =>
	runSubmit(["--key", key, "--source", source, "--wait"], text, cli(unit.home, waitSecs));

const settle = () => new Promise((resolve) => setTimeout(resolve, SETTLE_MS));

const status = (unit: Unit, key: string) => withSpool(unit.home, (spool) => spool.get(key)?.status);

const latePending = (unit: Unit) => withSpool(unit.home, (spool) => spool.latePending(5).map((row) => row.key));

test("a board answer that ends after its waiter gave up exits non-zero and is posted to the board chat once, and a restart does not post it again", { timeout: 60_000 }, async () => {
	const unit = await heldUnit("Xong rồi, WD-7 đã merge.");
	try {
		const exit = await submit(unit, "board-late-1", "board", "0.3");
		assert.equal(exit.code, 1);
		assert.match(exit.stdout, /did not end within/);
		assert.deepEqual(unit.chats(), []);

		unit.open();
		await until(() => unit.chats().length === 1, "the late answer on the board chat");
		assert.deepEqual(unit.chats(), [{ text: "Xong rồi, WD-7 đã merge.", task: "WD-7", request_id: "late-board-late-1" }]);
		const post = unit.board.seen.find((seen) => seen.url === "/api/v1/chat");
		assert.equal(post?.authorization, `Bearer ${BOARD_TOKEN}`);
		await settle();
		assert.equal(unit.chats().length, 1);
		assert.deepEqual(latePending(unit), []);

		await unit.stopDaemon();
		await unit.start();
		await settle();
		assert.equal(unit.chats().length, 1);
		assert.deepEqual(unit.telegram.texts(), []);
	} finally {
		await unit.close();
	}
});

test("a board answer that ends in time is printed and nothing is posted to the board chat", { timeout: 60_000 }, async () => {
	const unit = await heldUnit("Kịp giờ.");
	try {
		unit.open();
		const exit = await submit(unit, "board-in-time", "board", "20");
		assert.equal(exit.code, 0, exit.stdout);
		assert.equal(exit.stdout, "Kịp giờ.\n");
		await settle();
		assert.deepEqual(unit.chats(), []);
		assert.deepEqual(latePending(unit), []);
	} finally {
		await unit.close();
	}
});

test("a board row that finishes between the waiter's last poll and its abandon mark is printed and nothing is posted", { timeout: 60_000 }, async () => {
	const unit = await heldUnit("Vừa kịp.");
	const original = Spool.prototype.abandon;
	const nap = new Int32Array(new SharedArrayBuffer(4));
	let raced = false;
	Spool.prototype.abandon = function (key: string) {
		raced = true;
		unit.open();
		const deadline = Date.now() + 15_000;
		while (status(unit, key) !== "done") {
			assert.ok(Date.now() < deadline, "the daemon finishes the row while the waiter is held");
			Atomics.wait(nap, 0, 0, 20);
		}
		return original.call(this, key);
	};
	try {
		const exit = await submit(unit, "board-race", "board", "0.3");
		assert.equal(raced, true);
		assert.equal(exit.code, 0, exit.stdout);
		assert.equal(exit.stdout, "Vừa kịp.\n");
		await settle();
		assert.deepEqual(unit.chats(), []);
		assert.deepEqual(latePending(unit), []);
	} finally {
		Spool.prototype.abandon = original;
		await unit.close();
	}
});

test("a main row that outlives its waiter posts nothing to the board chat", { timeout: 60_000 }, async () => {
	const unit = await heldUnit("Trả lời cho main.");
	try {
		const exit = await submit(unit, "main-late", "main", "0.3");
		assert.equal(exit.code, 1);
		unit.open();
		await until(() => status(unit, "main-late") === "done", "the main row to finish");
		await settle();
		assert.deepEqual(unit.chats(), []);
		assert.deepEqual(latePending(unit), []);
	} finally {
		await unit.close();
	}
});

test("an abandoned board row whose answer is empty posts nothing and is not left pending", { timeout: 60_000 }, async () => {
	const unit = await heldUnit("");
	try {
		const exit = await submit(unit, "board-empty", "board", "0.3");
		assert.equal(exit.code, 1);
		unit.open();
		await until(() => status(unit, "board-empty") === "done", "the empty row to finish");
		await until(() => latePending(unit).length === 0, "the empty late answer to be settled");
		await settle();
		assert.deepEqual(unit.chats(), []);
		assert.equal(withSpool(unit.home, (spool) => spool.get("board-empty")?.result), "");
	} finally {
		await unit.close();
	}
});
