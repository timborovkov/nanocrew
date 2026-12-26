const LIST = 'https://models.dev/api.json';
const DAY = 24 * 60 * 60 * 1000;

/** What the list calls each provider, as in `src/services/prices.rs`. */
const LISTED_AS: Record<string, string> = {
    anthropic: 'anthropic',
    open_ai: 'openai',
    chat_gpt: 'openai',
    gemini: 'google',
    xai: 'xai',
    open_router: 'openrouter',
};

type Listed = Record<string, { models: Record<string, unknown> } | undefined>;

/** The names of public models. */
export class Names {
    constructor(private readonly listed: Record<string, Set<string>>) {}

    has(provider: string | null, model: string): boolean {
        return !!provider && !!this.listed[provider]?.has(model);
    }
}

export async function fetchNames(ask: typeof fetch = fetch): Promise<Names> {
    const response = await ask(LIST, { signal: AbortSignal.timeout(20_000) });

    if (!response.ok) {
        throw new Error(`The list of models answered ${response.status}`);
    }

    const list = (await response.json()) as Listed;
    const names = Object.entries(LISTED_AS).map(
        ([provider, listed]) => [provider, new Set(Object.keys(list[listed]!.models))] as const,
    );

    return new Names(Object.fromEntries(names));
}

/** The list, read again once a day. While that fails, the last one counts, if there is one. */
export class NameList {
    private names: Names | undefined;
    private readAt = 0;
    private reading: Promise<void> | undefined;

    constructor(private readonly read: () => Promise<Names> = fetchNames) {}

    async get(now: Date): Promise<Names | undefined> {
        if (now.getTime() - this.readAt >= DAY) {
            this.reading ??= this.update(now);
            await this.reading;
        }

        return this.names;
    }

    private async update(now: Date): Promise<void> {
        try {
            this.names = await this.read();
            this.readAt = now.getTime();
        } catch {
            // The next report tries again...
        } finally {
            this.reading = undefined;
        }
    }
}
