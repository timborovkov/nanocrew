/** Notes of single days that go along, for each agent. The server has the same limit, in `homes.rs`. */
const MAX_DAYS = 30;
/** How many files are only named, so the page can say that they stay behind. */
const MAX_NAMED = 2_000;

/** The most files that go along. The server takes no more in one .zip. */
const MAX_FILES = 10_000;

const HOMES = {
    openclaw: {
        /** A folder with one of these is an agent's. */
        marks: ['SOUL.md', 'IDENTITY.md', 'MEMORY.md', 'USER.md'],
        own: ['SOUL.md', 'AGENTS.md', 'IDENTITY.md', 'USER.md', 'MEMORY.md'],
        shared: ['automations.json', 'cron/jobs.json'],
    },
    hermes: {
        marks: ['SOUL.md', 'memories/MEMORY.md', 'memories/USER.md'],
        own: [
            'SOUL.md',
            'AGENTS.md',
            'HERMES.md',
            '.hermes.md',
            'memories/USER.md',
            'memories/MEMORY.md',
            'skills/.bundled_manifest',
            'cron/jobs.json',
        ],
        shared: [],
    },
};
/** Files OpenClaw goes by itself. Only their names go along. */
const RUNTIME = ['TOOLS.md', 'HEARTBEAT.md', 'BOOT.md'];
const ELSEWHERE = new Set([
    'node_modules',
    'sandboxes',
    'sessions',
    'skills',
    'templates',
    '__MACOSX',
]);

export type Home = keyof typeof HOMES;

export interface Packed {
    path: string;
    /** None if only its name goes along. */
    file?: Blob;
}

interface Chosen {
    path: string;
    file: Blob;
}

/**
 * The files in an app's folder that an import needs. No others leave this computer. They're the ones that
 * `homes.rs` opens, and both go by the cases in `tests/fixtures/import-homes.json`.
 */
export function pickFiles(files: Chosen[], source: Home): Packed[] {
    const { own, shared } = HOMES[source];
    const whole = new Set<string>();
    const named = new Set<string>();

    for (const { folder, home } of findAgents(
        files.map(({ path }) => path),
        source,
    )) {
        const skills = [`${folder}skills/`, ...(source === 'openclaw' ? [`${home}skills/`] : [])];
        const notes: string[] = [];

        own.forEach((name) => whole.add(folder + name));
        shared.forEach((name) => whole.add(home + name));

        for (const { path } of files) {
            const note = source === 'openclaw' && after(path, `${folder}memory/`);
            const inSkills = skills.map((start) => after(path, start)).find(Boolean);

            if (note && note.endsWith('.md')) {
                if (!note.includes('/')) {
                    notes.push(path);
                } else if (!note.startsWith('dreaming/')) {
                    named.add(path);
                }
            } else if (inSkills && !inSkills.split('/').some((part) => part.startsWith('.'))) {
                (inSkills.endsWith('/SKILL.md') ? whole : named).add(path);
            } else if (source === 'openclaw' && RUNTIME.some((name) => path === folder + name)) {
                named.add(path);
            }
        }

        // Those that aren't about one day come first, like on the server...
        notes.sort((a, b) => compareDays(nameOf(a), nameOf(b)));
        notes.forEach((path, at) => (at < MAX_DAYS ? whole : named).add(path));
    }

    // Notes before what's beside a skill, because there can be thousands of those...
    const others = files.filter(({ path }) => named.has(path) && !whole.has(path));
    const isNote = ({ path }: Chosen) => path.endsWith('.md') && !path.includes('/skills/');

    return [
        ...files.filter(({ path }) => whole.has(path)),
        ...[...others.filter(isNote), ...others.filter((file) => !isNote(file))]
            .slice(0, MAX_NAMED)
            .map(({ path }) => ({ path })),
    ];
}

function after(path: string, start: string): string | undefined {
    return path.startsWith(start) ? path.slice(start.length) : undefined;
}

interface Agent {
    /** The start of every path in its folder. */
    folder: string;
    /** The folder with what all agents share. */
    home: string;
}

function findAgents(paths: string[], source: Home): Agent[] {
    const known = new Set(paths);
    const folders = new Set(
        paths.flatMap((path) =>
            HOMES[source].marks
                .filter((mark) => path === mark || path.endsWith(`/${mark}`))
                .map((mark) => path.slice(0, path.length - mark.length)),
        ),
    );
    const sorted = [...folders]
        .filter((folder) => folder.split('/').every(mayHaveAgents))
        .toSorted((a, b) => a.split('/').length - b.split('/').length);
    const agents = new Map<string, Agent>();

    for (const folder of sorted) {
        const above = foldersAbove(folder).find((name) => agents.has(name));
        const inside = above === undefined ? undefined : folder.slice(above.length, -1);
        // What else is in an agent's folder is its own work, unless it's clearly another agent...
        const isAgent =
            inside === undefined ||
            (source === 'hermes'
                ? /^profiles\/[^/]+$/.test(inside)
                : !inside.includes('/') &&
                  known.has(`${folder}SOUL.md`) &&
                  known.has(`${folder}AGENTS.md`));

        if (isAgent) {
            agents.set(folder, { folder, home: foldersAbove(above ?? folder)[0] ?? '' });
        }
    }

    return [...agents.values()];
}

function mayHaveAgents(part: string): boolean {
    const isHome = part === '.openclaw' || part === '.hermes' || part.startsWith('.openclaw-');

    return (isHome || !part.startsWith('.')) && !ELSEWHERE.has(part);
}

/** The folders a folder is in, from the closest one up. */
function foldersAbove(folder: string): string[] {
    const parts = folder.split('/').slice(0, -1);

    return parts
        .map((_, at) =>
            parts
                .slice(0, at)
                .map((part) => `${part}/`)
                .join(''),
        )
        .toReversed();
}

function nameOf(path: string): string {
    return path.slice(path.lastIndexOf('/') + 1);
}

function compareDays(a: string, b: string): number {
    const isDay = (name: string) => /^\d/.test(name);

    if (isDay(a) !== isDay(b)) {
        return isDay(a) ? 1 : -1;
    }

    return a < b ? 1 : -1;
}

/** Put files into one .zip as they are, because a server only gets their names without the folders. */
export async function pack(files: Packed[]): Promise<File> {
    const parts: BlobPart[] = [];
    const list: BlobPart[] = [];
    let at = 0;
    let listed = 0;

    const contents = await Promise.all(
        files.map(async ({ path, file }) => ({
            name: new TextEncoder().encode(path),
            bytes: file ? new Uint8Array(await file.arrayBuffer()) : new Uint8Array(),
        })),
    );

    for (const { name, bytes } of contents) {
        // Names in UTF-8, nothing packed, no time...
        const shared = [
            ...[20, 0x800, 0, 0, 0x21].flatMap(short),
            ...[checksum(bytes), bytes.length, bytes.length].flatMap(long),
            ...short(name.length),
            ...short(0),
        ];
        const local = new Uint8Array([...long(0x04034b50), ...shared]);
        const line = new Uint8Array([
            ...long(0x02014b50),
            ...short(20),
            ...shared,
            ...short(0),
            ...short(0),
            ...short(0),
            ...long(0),
            ...long(at),
        ]);

        parts.push(local, name, bytes);
        list.push(line, name);
        at += local.length + name.length + bytes.length;
        listed += line.length + name.length;
    }

    const end = new Uint8Array([
        ...long(0x06054b50),
        ...short(0),
        ...short(0),
        ...short(files.length),
        ...short(files.length),
        ...long(listed),
        ...long(at),
        ...short(0),
    ]);

    return new File([...parts, ...list, end], 'folder.zip', { type: 'application/zip' });
}

function short(value: number): number[] {
    return [value & 0xff, (value >>> 8) & 0xff];
}

function long(value: number): number[] {
    return [...short(value), ...short(value >>> 16)];
}

const TABLE = Uint32Array.from({ length: 256 }, (_, index) => {
    let value = index;

    for (let bit = 0; bit < 8; bit++) {
        value = value & 1 ? 0xedb88320 ^ (value >>> 1) : value >>> 1;
    }

    return value;
});

/** The CRC-32 that a .zip has of every file. */
export function checksum(bytes: Uint8Array): number {
    let value = 0xffffffff;

    for (const byte of bytes) {
        value = (TABLE[(value ^ byte) & 0xff] ?? 0) ^ (value >>> 8);
    }

    return (value ^ 0xffffffff) >>> 0;
}

/** Why a folder is no use, if it isn't. */
export function refuseFolder(files: Packed[], source: Home): string | undefined {
    if (files.length > MAX_FILES) {
        return 'There are too many files in this folder. Choose the folder of one agent.';
    }

    if (files.some(({ file }) => file)) {
        return undefined;
    }

    return source === 'hermes'
        ? 'There’s no Hermes agent in this folder. It’s usually called .hermes.'
        : 'There’s no OpenClaw agent in this folder. It’s usually called .openclaw.';
}

/** Whether these are backups, which some browsers let people choose where a folder should be. */
export function areBackups(files: File[]): boolean {
    return files.every(
        ({ name, webkitRelativePath }) => !webkitRelativePath && /\.(zip|t?gz)$/i.test(name),
    );
}
