/** What can be open beside a chat, as its address says it. */
export type Beside =
    | { subagent: number }
    | { coding: number }
    | { upload: number }
    | { shared: number }
    | { pull: number };

/** The address of the chat that's open, with this beside it. Without anything, only the chat. */
export function besideAddress(url: string, beside?: Beside): string {
    const chat = url.split(/[?#]/)[0] ?? '';
    const [what] = Object.entries(beside ?? {});

    return what ? `${chat}?${what.join('=')}` : chat;
}

/** Only the panel's part of the page loads, and the chat stays where it is. There's one panel at a time. */
export const BESIDE = {
    only: [
        'subagent',
        'openedCoding',
        'openedFile',
        'pull',
        'artifact',
        'views',
        'artifactData',
        'artifactProblems',
    ],
    async: true,
    preserveScroll: true,
    preserveState: true,
};

/** Which file is at an address the server gave a chat. One that's still being sent isn't there yet. */
export function fileAt(href: string): Beside | undefined {
    const [, kind, id] =
        /^\/(nanos\/\d+\/uploads|nanos\/\d+\/given|groups\/\d+\/files)\/(\d+)$/.exec(href) ?? [];

    if (!kind) {
        return undefined;
    }

    return kind.endsWith('/uploads') ? { upload: Number(id) } : { shared: Number(id) };
}
