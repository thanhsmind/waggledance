import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { startWd, type Wd } from "../../src/app.ts";
import { Children } from "../../src/children.ts";
import { LOOK_NAME, Schedule, TIDY_NAME } from "../../src/schedule.ts";
import { brain, type Reply, type Request } from "../children/brain.ts";
import { config, fakeModel, fakeTelegram, type FakeTelegram, tempHome, timing, withSpool } from "../support.ts";

export const HOUR = 3_600_000;

export function withSchedule<T>(home: string, use: (schedule: Schedule) => T): T {
	const schedule = Schedule.open(join(home, "spool.db"));
	try {
		return use(schedule);
	} finally {
		schedule.close();
	}
}

export function withChildren<T>(home: string, use: (children: Children) => T): T {
	const children = Children.open(join(home, "spool.db"));
	try {
		return use(children);
	} finally {
		children.close();
	}
}

export function quietHome(): string {
	const home = tempHome();
	withSpool(home, (spool) =>
		withSchedule(home, (schedule) => {
			schedule.seedLook(Date.now(), spool);
			schedule.seedTidy(Date.now(), spool);
			schedule.removeRoutine(LOOK_NAME);
			schedule.removeRoutine(TIDY_NAME);
		}),
	);
	return home;
}

export function makeDue(home: string, name: string): void {
	const db = new DatabaseSync(join(home, "spool.db"));
	try {
		db.exec("PRAGMA busy_timeout = 5000");
		db.prepare("UPDATE routines SET next_at = ? WHERE name = ?").run(Date.now() - 1000, name);
	} finally {
		db.close();
	}
}

export const nextAt = (home: string, name: string) =>
	withSchedule(home, (schedule) => schedule.listRoutines().find((routine) => routine.name === name)?.nextAt ?? 0);

export type Running = {
	readonly wd: Wd;
	readonly telegram: FakeTelegram;
	readonly requests: Request[];
	stop(): Promise<void>;
};

export async function running(home: string, answer: (request: Request) => Reply): Promise<Running> {
	const telegram = await fakeTelegram([]);
	const mind = brain(answer);
	const { models } = fakeModel(mind.steps);
	const wd = await startWd({ config: config(home, telegram.api), models, log: () => {}, fetch, timing });
	return {
		wd,
		telegram,
		requests: mind.requests,
		stop: async () => {
			await wd.stop();
			await telegram.close();
		},
	};
}
