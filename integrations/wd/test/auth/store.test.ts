import assert from "node:assert/strict";
import { chmodSync, existsSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { test } from "node:test";
import { authFile, fileCredentialStore } from "../../src/auth.ts";
import { kill, PACKAGE_DIR, spawnTs, tempHome, until } from "../support.ts";
import { syntheticCredential } from "./openai-auth-stub.ts";

const FIXTURES = join(PACKAGE_DIR, "test", "auth", "fixtures");
const mode = (path: string) => statSync(path).mode & 0o777;
const LOCK_STEAL =
	"src/lock.ts deletes a lock whose pid is not yet written, so a second writer can overwrite the first: remove this todo when lock.ts treats an unstamped lock as held";
const onDisk = (home: string) => JSON.parse(readFileSync(authFile(home), "utf8")) as Record<string, Record<string, unknown>>;

test("the store round-trips a credential, lists it without secrets and deletes only that provider", async () => {
	const home = join(tempHome(), "wd");
	const store = fileCredentialStore(home);
	const codex = syntheticCredential("codex", Date.now() + 3_600_000);
	const key = { type: "api_key" as const, key: "sk-synthetic-store" };

	assert.deepEqual(await store.modify("openai-codex", async () => codex), codex);
	await store.modify("openai", async () => key);
	assert.deepEqual(await fileCredentialStore(home).read("openai-codex"), codex);
	assert.deepEqual(await fileCredentialStore(home).read("openai"), key);

	const listed = await store.list();
	assert.deepEqual(
		[...listed].sort((a, b) => a.providerId.localeCompare(b.providerId)),
		[
			{ providerId: "openai", type: "api_key" },
			{ providerId: "openai-codex", type: "oauth" },
		],
	);
	const shown = JSON.stringify(listed);
	for (const secret of [codex.type === "oauth" ? codex.access : "", "synthetic-refresh-codex", key.key]) {
		assert.ok(!shown.includes(secret), `list leaks a secret: ${shown}`);
	}

	await store.delete("openai-codex");
	assert.equal(await store.read("openai-codex"), undefined);
	assert.deepEqual(await store.read("openai"), key);
});

test("the first write creates the home at mode 700 and auth.json at mode 600, and a rewrite restores 600", async () => {
	const home = join(tempHome(), "fresh", "wd");
	assert.ok(!existsSync(home));
	const store = fileCredentialStore(home);
	await store.modify("openai-codex", async () => syntheticCredential("first", 0));
	assert.equal(mode(home), 0o700);
	assert.equal(mode(authFile(home)), 0o600);

	chmodSync(authFile(home), 0o644);
	await store.modify("openai-codex", async () => syntheticCredential("second", 0));
	assert.equal(mode(authFile(home)), 0o600);
	assert.equal(onDisk(home)["openai-codex"]?.refresh, "synthetic-refresh-second");
});

test("a writer killed while writing the new credential leaves the old auth.json whole and the store usable", async () => {
	const home = tempHome();
	const old = syntheticCredential("old", Date.now() + 3_600_000);
	await fileCredentialStore(home).modify("openai-codex", async () => old);
	const before = readFileSync(authFile(home), "utf8");

	const writer = spawnTs(join(FIXTURES, "stalled-writer.ts"), [home, "synthetic-access-new"], {});
	try {
		await until(() => writer.stdout.includes("paused"), "the writer to stall mid-write", 20000);
	} finally {
		await kill(writer);
	}
	assert.ok(!writer.stdout.includes("finished"));
	assert.equal(readFileSync(authFile(home), "utf8"), before);
	assert.deepEqual(await fileCredentialStore(home).read("openai-codex"), old);

	const next = syntheticCredential("after-kill", Date.now() + 3_600_000);
	assert.deepEqual(await fileCredentialStore(home).modify("openai-codex", async () => next), next);
	assert.deepEqual(await fileCredentialStore(home).read("openai-codex"), next);
});

test("two processes calling modify on the same provider at once never lose an update", { todo: LOCK_STEAL }, async () => {
	const home = tempHome();
	const count = 40;
	const startAt = String(Date.now() + 700);
	const writers = ["a", "b"].map((mark) => spawnTs(join(FIXTURES, "store-writer.ts"), [home, String(count), startAt, mark], {}));
	const codes = await Promise.all(writers.map((writer) => writer.exited));
	assert.deepEqual(codes, [0, 0], writers.flatMap((writer) => writer.stderr).join("\n"));
	const marks = onDisk(home)["openai-codex"]?.marks as string[];
	assert.equal(marks.length, 2 * count);
	for (const mark of ["a", "b"]) {
		assert.deepEqual(
			marks.filter((entry) => entry.startsWith(`${mark}-`)),
			Array.from({ length: count }, (_, at) => `${mark}-${at}`),
		);
	}
});

test("a second writer never overwrites the update of a writer that has just taken the lock", { todo: LOCK_STEAL }, async () => {
	const home = tempHome();
	const goFile = join(home, "go");
	const slow = spawnTs(join(FIXTURES, "slow-lock-writer.ts"), [home, goFile, "slow"], {});
	try {
		await until(() => slow.stdout.includes("unstamped"), "the slow writer to take the lock", 20000);
		const release = setTimeout(() => writeFileSync(goFile, ""), 300);
		await fileCredentialStore(home).modify("openai-codex", async (current) => {
			const marks = (current as { marks?: string[] } | undefined)?.marks ?? [];
			const deadline = Date.now() + 3000;
			while (!slow.stdout.includes("finished") && Date.now() < deadline) await new Promise((resolve) => setTimeout(resolve, 20));
			return { type: "oauth", access: "synthetic-access", refresh: "synthetic-refresh", expires: 0, marks: [...marks, "fast"] };
		});
		clearTimeout(release);
		writeFileSync(goFile, "");
		assert.equal(await slow.exited, 0, slow.stderr.join("\n"));
	} finally {
		if (slow.child.exitCode === null) await kill(slow);
	}
	assert.deepEqual([...((onDisk(home)["openai-codex"]?.marks as string[]) ?? [])].sort(), ["fast", "slow"]);
});

test("two stores on one home in one process serialize their modify calls", async () => {
	const home = tempHome();
	const stores = [fileCredentialStore(home), fileCredentialStore(home)];
	const bump = (mark: string) => async (current: unknown) => {
		const marks = (current as { marks?: string[] } | undefined)?.marks ?? [];
		await new Promise((resolve) => setImmediate(resolve));
		return { type: "oauth" as const, access: "synthetic-access", refresh: "synthetic-refresh", expires: 0, marks: [...marks, mark] };
	};
	await Promise.all(
		Array.from({ length: 30 }, (_, at) => (stores[at % 2] as (typeof stores)[number]).modify("openai-codex", bump(String(at)))),
	);
	const marks = onDisk(home)["openai-codex"]?.marks as string[];
	assert.deepEqual(
		[...marks].sort((a, b) => Number(a) - Number(b)),
		Array.from({ length: 30 }, (_, at) => String(at)),
	);
});
