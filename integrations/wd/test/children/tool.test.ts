import assert from "node:assert/strict";
import { join } from "node:path";
import { test } from "node:test";
import { Children } from "../../src/children.ts";
import type { Lane } from "../../src/spool.ts";
import { createChildrenTools } from "../../src/tools/children.ts";
import { tempHome } from "../support.ts";

async function run(lane: Lane, args: Record<string, unknown>, callId: string) {
	const store = Children.open(join(tempHome(), "spool.db"));
	try {
		const [task] = createChildrenTools({ store, laneOf: () => lane });
		assert.equal(task?.name, "task");
		const result = (await task.execute(args as never, { conversationId: 7, callId } as never)) as {
			output: { text: string }[];
			isError: boolean;
		};
		return { isError: result.isError, text: result.output[0]?.text ?? "", children: store.list().length };
	} finally {
		store.close();
	}
}

test("a task start from a child lane is refused and starts nothing, while the same call from ops starts a child", async () => {
	assert.deepEqual(await run("child-1", { action: "start", brief: "grandchild" }, "call-1"), {
		isError: true,
		text: "a child cannot start children.",
		children: 0,
	});
	assert.deepEqual(await run("ops", { action: "start", brief: "look" }, "call-2"), {
		isError: false,
		text: JSON.stringify({ id: 1, status: "working" }),
		children: 1,
	});
});
