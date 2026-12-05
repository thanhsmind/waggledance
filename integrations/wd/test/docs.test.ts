import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { test } from "node:test";
import { runCli, wdHome } from "../src/agent.ts";
import { loadConfig } from "../src/config.ts";

const PACKAGE_DIR = dirname(import.meta.dirname);
const REPO_ROOT = join(PACKAGE_DIR, "..", "..");
const DOCS = {
	runbook: "integrations/wd/CUTOVER.md",
	readme: "integrations/wd/README.md",
	delivery: "docs/history/wd-pi-durable/delivery.md",
	unit: "integrations/wd/wd.service",
	pkg: "integrations/wd/package.json",
} as const;

function read(path: string): string {
	return readFileSync(join(REPO_ROOT, path), "utf8");
}

const runbook = read(DOCS.runbook);
const readme = read(DOCS.readme);
const delivery = read(DOCS.delivery);
const unitText = read(DOCS.unit);
const pkg = JSON.parse(read(DOCS.pkg)) as { bin: Record<string, string>; scripts: Record<string, string> };

const KEY = /\b(?:WD_[A-Z0-9_]*[A-Z0-9]|TASKBOARD_[A-Z0-9_]*[A-Z0-9]|OPENAI_API_KEY)\b/g;
const TOKEN_SHAPED = /[A-Za-z0-9_:-]{40,}/;
const SENTINEL = "probe/sentinel";
const BASE_FILE: Record<string, string> = { WD_TELEGRAM_TOKEN: "probe-telegram", WD_OWNER_CHAT_ID: "42", OPENAI_API_KEY: "probe-openai" };

function tokenShaped(text: string): string[] {
	return [...text.matchAll(new RegExp(TOKEN_SHAPED, "g"))].map((m) => `offset ${m.index}, ${m[0].length} characters`);
}

function keysNamed(text: string): Set<string> {
	return new Set(text.match(KEY) ?? []);
}

function shellVariables(text: string): Set<string> {
	return new Set([...text.matchAll(/(?:\bexport\s+|\bread\s+(?:-\S+\s+)*)([A-Z][A-Z0-9_]*)\b/g)].map((m) => m[1] as string));
}

function unitSettings(text: string): [string, string][] {
	return text
		.split("\n")
		.map((line) => line.trim())
		.filter((line) => /^[A-Za-z]+=/.test(line))
		.map((line) => [line.slice(0, line.indexOf("=")), line.slice(line.indexOf("=") + 1)]);
}

const unit = unitSettings(unitText);

function unitValue(name: string): string {
	const found = unit.filter(([key]) => key === name);
	assert.equal(found.length, 1, `wd.service sets ${name} once`);
	return (found[0] as [string, string])[1];
}

function unitEnvironment(): Map<string, string> {
	const pairs = unit.filter(([key]) => key === "Environment").map(([, value]) => value);
	return new Map(pairs.map((pair) => [pair.slice(0, pair.indexOf("=")), pair.slice(pair.indexOf("=") + 1)]));
}

function outcome(load: () => unknown): string {
	try {
		return JSON.stringify(load());
	} catch (error) {
		return `error: ${error instanceof Error ? error.message : String(error)}`;
	}
}

function load(env: Record<string, string>, file: Record<string, string>): string {
	const text = Object.entries(file)
		.map(([name, value]) => `${name}=${value}`)
		.join("\n");
	return outcome(() => loadConfig({ WD_ENV_FILE: "/probe/wd.env", ...env }, { repoRoot: undefined, readFile: () => text }));
}

function configReads(key: string): boolean {
	const base = load({}, BASE_FILE);
	const withoutKey = Object.fromEntries(Object.entries(BASE_FILE).filter(([name]) => name !== key));
	return (
		load({}, withoutKey) !== base ||
		load({}, { ...BASE_FILE, [key]: SENTINEL }) !== base ||
		load({ [key]: SENTINEL }, BASE_FILE) !== base ||
		load({ [key]: "" }, BASE_FILE) !== base
	);
}

function agentReads(key: string): boolean {
	if (wdHome({ [key]: SENTINEL }) !== wdHome({})) return true;
	const home = mkdtempSync(join(tmpdir(), "wd-docs-"));
	try {
		const run = spawnSync(
			process.execPath,
			["--experimental-strip-types", "--no-warnings", "src/cli.ts", "agent", "--message", "[waggledance#probe #1] probe"],
			{
				cwd: PACKAGE_DIR,
				encoding: "utf8",
				timeout: 5000,
				env: { PATH: process.env.PATH ?? "", [key]: "not-a-number", HOME: home, WD_HOME: join(home, "wd") },
			},
		);
		return run.status !== 0 && run.stdout.includes(key);
	} finally {
		rmSync(home, { recursive: true, force: true });
	}
}

function codeFragments(markdown: string): string[] {
	const out: string[] = [];
	markdown.split(/^\s*```.*$/m).forEach((part, index) => {
		if (index % 2 === 1) out.push(...part.split("\n"));
		else for (const match of part.matchAll(/`([^`\n]+)`/g)) out.push(match[1] as string);
	});
	return out;
}

const LOG_LINES = new Set([...read("integrations/wd/src/main.ts").matchAll(/\blog\("([^"]+)"\)/g)].map((m) => m[1] as string));

type Command = { readonly verb: string; readonly flags: string[]; readonly from: string };

function commandsNamed(markdown: string): Command[] {
	const out: Command[] = [];
	for (const fragment of codeFragments(markdown)) {
		if (LOG_LINES.has(fragment.trim())) continue;
		const match = /(?:^|[\s|(])(?:wd|\S*cli\.ts"?)\s+([a-z][a-z-]*)(.*)$/.exec(fragment);
		if (match === null) continue;
		const rest = (match[2] as string).split(/;|\s(?:\||&&|\|\|)\s/)[0] as string;
		out.push({ verb: match[1] as string, flags: rest.match(/(?<![\w-])--[a-z][a-z-]*/g) ?? [], from: fragment.trim() });
	}
	return out;
}

async function cliError(argv: string[]): Promise<string> {
	const home = mkdtempSync(join(tmpdir(), "wd-docs-"));
	try {
		const result = await runCli(argv, async () => "", { env: { WD_HOME: home } });
		assert.notEqual(result.code, 0, `${argv.join(" ")} stops before any run`);
		return (JSON.parse(result.stdout) as { error: string }).error;
	} finally {
		rmSync(home, { recursive: true, force: true });
	}
}

test("every env key the runbook, README and delivery record name is one wd reads or the unit sets", () => {
	const shell = shellVariables(runbook);
	const unitEnv = unitEnvironment();
	const named = new Set([...keysNamed(runbook), ...keysNamed(readme), ...keysNamed(delivery)]);
	assert.ok(named.size > 0, "the docs name env keys");
	const unread = [...named].filter((key) => !shell.has(key) && !unitEnv.has(key) && !configReads(key) && !agentReads(key));
	assert.deepEqual(unread, [], "keys the docs name that no code reads, the unit does not set and the runbook does not assign");
});

test("wd agent and the wd process take their state directory from the same WD_HOME", () => {
	const home = "/probe/wd-home";
	assert.equal(wdHome({ WD_HOME: home }), home);
	assert.equal((JSON.parse(load({ WD_HOME: home }, BASE_FILE)) as { home: string }).home, home);
	assert.equal(wdHome({}), (JSON.parse(load({}, BASE_FILE)) as { home: string }).home);
});

test("the env file keys in the runbook and README are exactly the keys wd requires", () => {
	const block = /```text\n([\s\S]*?)```/.exec(runbook);
	assert.ok(block, "the runbook shows the env file as a text block");
	const runbookKeys = [...(block[1] as string).matchAll(/^([A-Z][A-Z0-9_]*)=/gm)].map((m) => m[1] as string).sort();
	const section = /## Run it\n([\s\S]*?)\n## /.exec(readme);
	assert.ok(section, "the README has a Run it section");
	const readmeKeys = [...(section[1] as string).matchAll(/^\| `([A-Z][A-Z0-9_]*)` \|/gm)].map((m) => m[1] as string).sort();
	const base = load({}, BASE_FILE);
	assert.doesNotMatch(base, /^error/, "the probe file is a full config");
	const required = Object.keys(BASE_FILE).filter((key) => {
		const withoutKey = Object.fromEntries(Object.entries(BASE_FILE).filter(([name]) => name !== key));
		return load({}, withoutKey) === `error: missing required key ${key}`;
	});
	assert.deepEqual(runbookKeys, required.sort());
	assert.deepEqual(readmeKeys, runbookKeys);
});

test("every wd verb and flag the runbook and README name is one the CLI accepts", async () => {
	for (const [name, markdown] of [
		["runbook", runbook],
		["README", readme],
	] as const) {
		const commands = commandsNamed(markdown);
		assert.ok(commands.length > 0, `the ${name} names wd commands`);
		for (const { verb, flags, from } of commands) {
			assert.doesNotMatch(await cliError([verb]), /^usage:/, `${name}: \`${from}\` names verb ${verb}`);
			for (const flag of flags) {
				assert.doesNotMatch(await cliError([verb, flag]), /Unknown option|^usage:/, `${name}: \`${from}\` names ${flag}`);
			}
		}
	}
});

test("wd.service matches what the runbook and README say about it", () => {
	const assumed = /`wd\.service` assumes `\$HOME\/([^`]+)`/.exec(runbook);
	assert.ok(assumed, "the runbook names the checkout wd.service assumes");
	assert.equal(unitValue("WorkingDirectory"), `%h/${assumed[1]}/integrations/wd`);
	assert.match(runbook, /`WorkingDirectory` is `\$WD_REPO\/integrations\/wd`/);
	const environmentFile = unitValue("EnvironmentFile").replace(/^%h\//, "~/");
	assert.ok(runbook.includes(`\`${environmentFile}\``), `the runbook names ${environmentFile}`);
	assert.ok(readme.includes(`\`${environmentFile}\``), `the README names ${environmentFile}`);
	assert.equal(unitEnvironment().get("TASKBOARD_AGENT"), "wd");
	assert.match(runbook, /`TASKBOARD_AGENT=wd` is already in `wd\.service` as an `Environment=` line/);
	assert.match(readme, /sets `TASKBOARD_AGENT=wd`/);
	const execStart = unitValue("ExecStart");
	assert.ok(execStart.startsWith("/usr/bin/env node "), "ExecStart runs node through /usr/bin/env");
	assert.match(runbook, /`\/usr\/bin\/env node`/);
	assert.equal(execStart.slice("/usr/bin/env ".length), pkg.scripts.start);
	const script = execStart.split(/\s+/).at(-1) as string;
	assert.ok(existsSync(join(PACKAGE_DIR, script)), `${script} exists`);
});

test("the daemon's cli line and the wd bin point at the CLI that exists", () => {
	assert.equal(pkg.bin.wd, "src/cli.ts");
	assert.ok(existsSync(join(PACKAGE_DIR, pkg.bin.wd)));
	const cli = /cli = "node --experimental-strip-types --no-warnings %s(\/[^"]+)"/.exec(runbook);
	assert.ok(cli, "the runbook prints the daemon's cli line");
	assert.ok(existsSync(join(REPO_ROOT, cli[1] as string)), `${cli[1]} exists`);
});

test("the runbook warns against setup openclaw --remove in bold", () => {
	assert.match(runbook, /\*\*Do not run `waggledance setup openclaw --remove`[^*\n]*\*\*/i);
});

test("the README links the runbook", () => {
	assert.match(readme, /\]\(CUTOVER\.md\)/);
	assert.ok(existsSync(join(REPO_ROOT, DOCS.runbook)));
});

test("the delivery record names the runbook as the owner's step", () => {
	const section = /## What is left for the owner\n([\s\S]*?)(?:\n## |$)/.exec(delivery);
	assert.ok(section, "the delivery record has a What is left for the owner section");
	assert.ok((section[1] as string).includes(`\`${DOCS.runbook}\``), "the owner's steps name the runbook");
});

test("the token check catches token-shaped values", () => {
	const fakes = [`sk-proj-${"a1B2".repeat(12)}`, `123456789:${"AbC_d-".repeat(6)}`];
	for (const fake of fakes) assert.equal(tokenShaped(`KEY=${fake}\n`).length, 1);
});

test("none of the docs or the unit holds a token-shaped value", () => {
	for (const path of Object.values(DOCS)) {
		assert.deepEqual(tokenShaped(read(path)), [], `${path} holds no token-shaped value`);
	}
});
