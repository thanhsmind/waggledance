#!/usr/bin/env -S node --experimental-strip-types
import { runCli } from "./agent.ts";

async function readStdin(): Promise<string> {
	const chunks: Buffer[] = [];
	for await (const chunk of process.stdin) chunks.push(chunk as Buffer);
	return Buffer.concat(chunks).toString("utf8");
}

const result = await runCli(process.argv.slice(2), readStdin, { env: process.env });
process.stdout.write(result.stdout);
if (result.code !== 0) process.stderr.write(result.stdout);
process.exitCode = result.code;
