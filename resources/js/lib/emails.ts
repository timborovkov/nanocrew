/** An email that a connected tool sends or saves, so a card can show it as one. */
export interface Email {
    does: 'send' | 'draft';
    /** Who it's for and what it's about. Each value is one line. */
    lines: [string, string][];
    text: string;
    /** Every other input. Whoever answers has to see those too. */
    rest: Record<string, unknown>;
}

// What servers call them, without capitals and underscores. The first that fits counts.
const TO = [
    'to',
    'torecipients',
    'recipients',
    'recipient',
    'toemails',
    'toemail',
    'toaddresses',
    'toaddress',
];
const CC = ['cc', 'ccrecipients'];
const BCC = ['bcc', 'bccrecipients'];
const SUBJECT = ['subject'];
const TEXT = [
    'body',
    'textbody',
    'bodytext',
    'plaintext',
    'text',
    'message',
    'content',
    'htmlbody',
    'bodyhtml',
    'html',
];

/** What makes a draft, together with that word. */
const SAVES = ['create', 'save', 'write', 'make', 'update', 'compose', 'new'];

/**
 * Nothing if a call isn't plainly one. Then the card shows it as it is. `src/actions/messaging/emails.rs`
 * goes by the same rules, and `tests/fixtures/emails.json` holds both to the same answers.
 */
export function emailOf(tool: string, input: Record<string, unknown>): Email | undefined {
    const does = whatItDoes(tool);
    const rest = new Map(Object.entries(input));

    /** Take the first of these inputs that can be read as what it should be. */
    function take(names: string[], read: (value: unknown) => string | undefined) {
        for (const wanted of names) {
            for (const [name, value] of rest) {
                const found = plain(name) === wanted ? read(value) : undefined;

                if (found !== undefined) {
                    rest.delete(name);

                    return found;
                }
            }
        }

        return undefined;
    }

    const to = take(TO, addresses);
    const copies = { Cc: take(CC, addresses), Bcc: take(BCC, addresses) };
    const subject = take(SUBJECT, line);
    const text = take(TEXT, (value) => (typeof value === 'string' ? value : undefined));

    if (!does || to === undefined || subject === undefined || text === undefined) {
        return undefined;
    }

    const lines = Object.entries({ To: to, ...copies, Subject: subject }).flatMap(
        ([label, value]): [string, string][] => (value === undefined ? [] : [[label, value]]),
    );
    const isNoCopy = ([name, value]: [string, unknown]) =>
        [...CC, ...BCC].includes(plain(name)) && isEmpty(value);

    return {
        does,
        lines,
        text,
        rest: Object.fromEntries([...rest].filter((one) => !isNoCopy(one))),
    };
}

/** Going by the words in the tool's name, because its owner says yes to exactly this. */
function whatItDoes(tool: string): Email['does'] | undefined {
    const at = tool.indexOf('__');
    const words = tool
        .slice(at + 2)
        .replace(/([a-z0-9])(?=[A-Z])/g, '$1 ')
        .toLowerCase()
        .split(/[^a-z0-9]+/)
        .filter(Boolean);
    const [sends, drafts] = [words.includes('send'), words.includes('draft')];

    if (at < 1 || sends === drafts) {
        return undefined;
    }

    if (sends) {
        return 'send';
    }

    return words[0] === 'draft' || SAVES.some((word) => words.includes(word)) ? 'draft' : undefined;
}

function plain(name: string): string {
    return name.replace(/[_-]/g, '').toLowerCase();
}

function addresses(value: unknown): string | undefined {
    const all = (Array.isArray(value) ? value : [value]).map(line);

    return all.length > 0 && all.every((address) => address?.includes('@'))
        ? all.join(', ')
        : undefined;
}

function line(value: unknown): string | undefined {
    return typeof value === 'string' && !value.includes('\n') ? value : undefined;
}

function isEmpty(value: unknown): boolean {
    return value === null || value === '' || (Array.isArray(value) && value.length === 0);
}
