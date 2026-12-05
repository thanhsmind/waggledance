import { fauxAssistantMessage } from "@earendil-works/pi-ai/providers/faux";
import assert from "node:assert/strict";
import { join } from "node:path";
import { test } from "node:test";
import { startWd } from "../../src/app.ts";
import { LOOK_NAME, Schedule } from "../../src/schedule.ts";
import { config, fakeModel, fakeTelegram, lastUserText, message, OWNER, tempHome, timing, until, withSpool } from "../support.ts";
import { callTool, type ToolSeen } from "../tools/scratch.ts";

test("the owner asks for a reminder in 1s: wake_set stores it, wd fires it, and the model's answer reaches Telegram", async () => {
	const home = tempHome();
	withSpool(home, (spool) => {
		const schedule = Schedule.open(join(home, "spool.db"));
		schedule.seedLook(Date.now(), spool);
		schedule.removeRoutine(LOOK_NAME);
		schedule.close();
	});
	const note = "nhắc anh uống nước";
	const seen: ToolSeen[] = [];
	const woken: string[] = [];
	const telegram = await fakeTelegram([message(1, OWNER, "1 giây nữa nhắc anh uống nước")]);
	const { models } = fakeModel([
		callTool("wake_set", { note, in: "1s", for_owner: true }, "call-remind"),
		(transcript) => {
			const result = transcript.messages.filter((entry) => entry.role === "toolResult").at(-1);
			const text = result?.content.flatMap((block) => (block.type === "text" ? [block.text] : [])).join("") ?? "";
			seen.push({ isError: result?.isError ?? true, text, details: undefined });
			return fauxAssistantMessage("Đã hẹn.");
		},
		(transcript) => {
			woken.push(lastUserText(transcript));
			return fauxAssistantMessage("Đến giờ uống nước rồi anh.");
		},
	]);
	const wd = await startWd({ config: config(home, telegram.api), models, log: () => {}, fetch, timing });
	try {
		await until(() => telegram.texts().includes("Đến giờ uống nước rồi anh."), "the wake's answer to reach Telegram", 15000);
	} finally {
		await wd.stop();
		await telegram.close();
	}
	assert.equal(seen[0]?.isError, false, seen[0]?.text);
	const wake = JSON.parse(seen[0]?.text ?? "{}") as { id: number; conversation: string; setBy: string };
	assert.deepEqual([wake.conversation, wake.setBy], ["owner", "owner"]);
	assert.deepEqual(telegram.texts(), ["Đã hẹn.", "Đến giờ uống nước rồi anh."]);
	assert.equal(woken.length, 1);
	assert.match(woken[0] ?? "", new RegExp(`^\\[lịch: wake ${wake.id}, hẹn .*, đặt bởi owner\\]\\n${note}$`));
	const row = withSpool(home, (spool) => spool.get(`wake-${wake.id}`));
	assert.deepEqual([row?.source, row?.conversation, row?.status, row?.delivered], ["schedule", "owner", "done", 1]);
});
