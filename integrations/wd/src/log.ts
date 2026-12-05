export type Logger = (line: string) => void;

export type RedactingLogger = Logger & { readonly hide: (secret: string) => void };

export function createLogger(secrets: readonly string[], write: (line: string) => void): RedactingLogger {
	let hidden: string[] = [];
	const hide = (value: string) => {
		if (value === "" || hidden.includes(value)) return;
		hidden = [...hidden, value].sort((a, b) => b.length - a.length);
	};
	for (const value of secrets) hide(value);
	const log = (line: string) => {
		let safe = line;
		for (const value of hidden) safe = safe.split(value).join("[redacted]");
		write(safe);
	};
	return Object.assign(log, { hide });
}

export function describeError(error: unknown): string {
	return error instanceof Error ? error.message : String(error);
}
