import type { Block, OwnPage, Version } from '@/lib/pages';
import type { ListView } from '@/lib/records';

/** What a nano can make for someone to look at. Pages were there first, so the server calls all of them that. */
export type Kind = 'page' | 'document' | 'code' | 'drawing' | 'html' | 'sheet';

export const KINDS: Record<Kind, string> = {
    page: 'Page',
    document: 'Document',
    code: 'Code',
    drawing: 'Drawing',
    html: 'HTML',
    sheet: 'Spreadsheet',
};

/** One version of an artifact. A page has blocks, and everything else has its source. */
export interface Shown {
    number: number;
    saved_at: string;
    blocks: Block[];
    source: string | null;
    /** The pictures in the source by their keys, as addresses that hold all of them. */
    inlined: Record<string, string>;
    /** Whether it uses a library or a font that this install doesn't load. */
    misses_libraries: boolean;
    /** Not for a drawing that would freeze the browser. */
    can_show: boolean;
}

/** An artifact that's open, as whoever may use its nano sees it. */
export interface Opened {
    page: OwnPage;
    /** The version on screen. */
    shown: Shown;
    versions: Version[];
    /** Whether this person may share, rename, restore and delete it. */
    mayManage: boolean;
}

/** The source with its pictures in it, so it works anywhere. `sources::picture` says what stands for one. */
export function withPictures(source: string, inlined: Record<string, string>): string {
    return source.replaceAll(
        /picture:([A-Za-z0-9]{32})(?![A-Za-z0-9])/g,
        (named: string, key: string) => inlined[key] ?? named,
    );
}

/** Whether its source isn't what people came to see. */
export function hasPreview(kind: Kind): boolean {
    return kind !== 'page' && kind !== 'code';
}

/** The kinds there are among some, to choose one of. */
export function kindsIn(pages: { kind: Kind }[]): { value: Kind; label: string }[] {
    const known = new Set(pages.map(({ kind }) => kind));

    return (Object.keys(KINDS) as Kind[])
        .filter((kind) => known.has(kind))
        .map((kind) => ({ value: kind, label: KINDS[kind] }));
}

/** Every list that's shown on a page, once. */
export function listsOf(views: ListView[]): number[] {
    return [...new Set(views.flatMap(({ reads }) => reads))];
}

/** Where an artifact opens: beside the chat at an address, or over the whole screen. */
export function besideChat(url: string, id: number, revision?: number): string {
    return `${url.split(/[?#]/)[0]}?artifact=${id}${revision ? `&revision=${revision}` : ''}`;
}

export function fullScreen(id: number, revision?: number): string {
    return `/pages/${id}${revision ? `?revision=${revision}` : ''}`;
}

/** Without the chat, as the app that someone can put on their home screen. */
export function onItsOwn(id: number): string {
    return `/pages/${id}/app`;
}

/**
 * A drawing as the address of an image. Browsers run no code in one and load nothing for it, which is
 * why nothing may ever put a drawing on the page itself.
 */
export function asImage(source: string): string {
    return `data:image/svg+xml;charset=utf-8,${encodeURIComponent(source.toWellFormed())}`;
}

const ENDINGS = new Map(
    Object.entries({
        bash: 'sh',
        'c#': 'cs',
        'c++': 'cpp',
        csharp: 'cs',
        elixir: 'ex',
        go: 'go',
        haskell: 'hs',
        javascript: 'js',
        kotlin: 'kt',
        markdown: 'md',
        'objective-c': 'm',
        perl: 'pl',
        powershell: 'ps1',
        python: 'py',
        ruby: 'rb',
        rust: 'rs',
        shell: 'sh',
        text: 'txt',
        typescript: 'ts',
        yaml: 'yml',
    }),
);

/** The ending of a file with this in it. Most short names of languages are one already, like `css`. */
function endingOf(kind: Kind, language: string | null): string {
    if (kind === 'html') {
        return 'html';
    }

    if (kind === 'sheet') {
        return 'xlsx';
    }

    if (kind !== 'code') {
        return kind === 'drawing' ? 'svg' : 'md';
    }

    const name = language?.toLowerCase() ?? '';

    return ENDINGS.get(name) ?? (/^[a-z0-9]{1,5}$/.test(name) ? name : 'txt');
}

/** A name that every system takes. A title that already is a file's name stays one. */
export function fileName(title: string, kind: Kind, language: string | null): string {
    const ending = `.${endingOf(kind, language)}`;
    const name = title
        // Slashes, what Windows refuses, and everything that can't be seen...
        .replaceAll(/[\\/:*?"<>|\p{C}\p{Zl}\p{Zp}]+/gu, ' ')
        .replaceAll(/\s+/g, ' ')
        .replaceAll(/^[ .]+|[ .]+$/g, '');
    const base = name.toLowerCase().endsWith(ending) ? name.slice(0, -ending.length) : name;

    return `${[...base].slice(0, 80).join('').trim() || KINDS[kind]}${ending}`;
}

/** What `/p/frame` gives an artifact, in a file that has nowhere to save anything and no nano to write to. */
const REMEMBERS_NOTHING = `<meta charset="utf-8"><script>
(() => {
    const refuses = (why) => async () => {
        throw Object.assign(new Error(why), { name: 'ReadOnly' });
    };
    const refuse = refuses('Nothing can be saved here.');
    const part = Object.freeze({
        get: () => undefined,
        all: () => ({}),
        set: refuse,
        remove: refuse,
        update: refuse,
        onChange: () => () => undefined,
    });
    window.nanocrew = Object.freeze({
        shared: part,
        mine: part,
        canSave: false,
        send: refuses('No message can be sent from here.'),
        canSend: false,
    });
})();
</script>
`;

/** HTML that also runs as a file of its own, where nothing gives it `nanocrew`. */
export function alone(source: string): string {
    if (!/\bnanocrew\b/.test(source)) {
        return source;
    }

    // Before the doctype, it would look different. After it, the browser puts this in the head by itself...
    const [start = ''] = /^\s*(?:<!--[^]*?-->\s*)*<!doctype[^>]*>\s*/i.exec(source) ?? [];

    return `${start}${REMEMBERS_NOTHING}${source.slice(start.length)}`;
}

/**
 * Save the source as a file. Its address is on our own site, so it never says what's in it: a browser that
 * opened a drawing there would run it as a part of the app.
 */
export function download(name: string, source: string | Blob): void {
    const file = new Blob([source], { type: 'application/octet-stream' });
    const address = URL.createObjectURL(file);
    const link = document.createElement('a');

    link.href = address;
    link.download = name;
    link.click();
    setTimeout(() => URL.revokeObjectURL(address), 60_000);
}
