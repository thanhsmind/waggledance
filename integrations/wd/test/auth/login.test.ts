import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { readFileSync, statSync } from "node:fs";
import { join } from "node:path";
import { test } from "node:test";
import { pathToFileURL } from "node:url";
import { runCli } from "../../src/agent.ts";
import { authFile } from "../../src/auth.ts";
import { PACKAGE_DIR, tempHome, until } from "../support.ts";
import { ACCOUNT_ID, LOGGED_IN, type StubCall } from "./openai-auth-stub.ts";

const CLI = join(PACKAGE_DIR, "src", "cli.ts");
const STUB = pathToFileURL(join(PACKAGE_DIR, "test", "auth", "fixtures", "stub-openai.ts")).href;
const quote = (value: string) => `'${value.replaceAll("'", `'\\''`)}'`;

test("wd login on a terminal prints the sign-in URL, stores the subscription credential and prints no token", async () => {
	const root = tempHome();
	const home = join(root, "wd");
	const fetchLog = join(root, "fetch.jsonl");
	const command = [process.execPath, "--experimental-strip-types", "--no-warnings", `--import=${STUB}`, CLI, "login", "--provider", "openai-codex"].map(quote).join(" ");
	const child = spawn("script", ["-qefc", command, "/dev/null"], {
		cwd: PACKAGE_DIR,
		env: { PATH: process.env.PATH ?? "", HOME: root, SHELL: "/bin/sh", TERM: "dumb", WD_HOME: home, WD_TEST_FETCH_LOG: fetchLog },
		stdio: ["pipe", "pipe", "pipe"],
	});
	let output = "";
	child.stdout.on("data", (chunk: Buffer) => {
		output += chunk.toString();
	});
	child.stderr.on("data", (chunk: Buffer) => {
		output += chunk.toString();
	});
	let code: number | null | undefined;
	child.on("exit", (exit) => {
		code = exit;
	});
	try {
		await until(() => output.includes("Select OpenAI Codex login method:"), "the login method prompt", 20000);
		child.stdin.write("browser\r");
		await until(() => output.includes("paste the authorization code"), "the authorization code prompt", 20000);
		const shown = /Open this URL to sign in: (\S+)/.exec(output)?.[1];
		assert.ok(shown !== undefined, output);
		const url = new URL(shown);
		assert.equal(`${url.origin}${url.pathname}`, "https://auth.openai.com/oauth/authorize");
		const state = url.searchParams.get("state");
		assert.ok(state !== null && state !== "");
		child.stdin.write(`synthetic-code#${state}\r`);
		await until(() => code !== undefined, "wd login to exit", 20000);
	} finally {
		child.stdin.end();
		if (code === undefined) child.kill("SIGKILL");
	}

	assert.equal(code, 0, output);
	assert.match(output, /"status":"ok","provider":"openai-codex"/);
	for (const secret of [LOGGED_IN.access, LOGGED_IN.refresh]) assert.ok(!output.includes(secret), `output leaks a token: ${output}`);

	const calls = readFileSync(fetchLog, "utf8")
		.trim()
		.split("\n")
		.map((line) => JSON.parse(line) as StubCall);
	assert.deepEqual(calls, [{ grant: "authorization_code", code: "synthetic-code", refreshToken: null }]);

	const stored = JSON.parse(readFileSync(authFile(home), "utf8"))["openai-codex"];
	assert.equal(stored.type, "oauth");
	assert.equal(stored.access, LOGGED_IN.access);
	assert.equal(stored.refresh, LOGGED_IN.refresh);
	assert.equal(stored.accountId, ACCOUNT_ID);
	assert.equal(statSync(authFile(home)).mode & 0o777, 0o600);
});

test("chooseOption maps a number, an id, a label or Enter to the option id and rejects an unknown answer", async () => {
	const { chooseOption } = await import("../../src/agent.ts");
	const prompt = {
		type: "select" as const,
		message: "Select login method:",
		options: [
			{ id: "browser", label: "Browser login" },
			{ id: "device", label: "Device code" },
		],
	};
	assert.equal(chooseOption(prompt, ""), "browser");
	assert.equal(chooseOption(prompt, "2"), "device");
	assert.equal(chooseOption(prompt, " device "), "device");
	assert.equal(chooseOption(prompt, "browser login"), "browser");
	assert.equal(chooseOption(prompt, "3"), undefined);
	assert.equal(chooseOption(prompt, "0"), undefined);
	assert.equal(chooseOption(prompt, "nope"), undefined);
	assert.equal(chooseOption({ ...prompt, options: [] }, ""), undefined);
});

test("wd login for the default hive provider refuses and points at HIVE_API_KEY in WD_ENV_FILE", async () => {
	const root = tempHome();
	const result = await runCli(["login"], async () => "", { env: { WD_HOME: join(root, "wd") } });
	assert.notEqual(result.code, 0);
	assert.match(result.stdout, /HIVE_API_KEY in WD_ENV_FILE/);
});
