import { Spool } from "../../src/spool.ts";

const [path, countText, startAt] = process.argv.slice(2);
const count = Number(countText);
while (Date.now() < Number(startAt)) await new Promise((resolve) => setTimeout(resolve, 2));
const spool = Spool.open(path ?? "");
let inserted = 0;
for (let index = 0; index < count; index++) {
	if (spool.insert({ key: `k-${index}`, source: "test", text: `row ${index}`, deliver: false, conversation: "ops" }))
		inserted += 1;
}
spool.close();
process.stdout.write(`inserted ${inserted}\n`);
