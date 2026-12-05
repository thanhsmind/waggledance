export type Logger = (line: string) => void;

export function createLogger(secrets: readonly string[], write: (line: string) => void): Logger {
	const hidden = secrets.filter((value) => value !== "").sort((a, b) => b.length - a.length);
	return (line) => {
		let safe = line;
		for (const value of hidden) safe = safe.split(value).join("[redacted]");
		write(safe);
	};
}

export function describeError(error: unknown): string {
	return error instanceof Error ? error.message : String(error);
}
