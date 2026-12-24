/** Notes of single days that go along, for each agent. The server has the same limit, in `homes.rs`. */
const MAX_DAYS = 30;
/** How many files are only named, so the page can say that they stay behind. */
const MAX_NAMED = 2_000;

/** The most files that go along. The server takes no more in one .zip. */
const MAX_FILES = 10_000;
/** How much all of it can come to, like for every upload of an import. */
const MAX_BYTES = 10 * 1024 * 1024;
/** Longer or deeper than this is no real file. The server has the same limits. */
const MAX_PATH = 1_000;
const MAX_DEPTH = 40;

const HOMES = {
    openclaw: {
        /** A folder with one of these is an agent's. */
        marks: ['SOUL.md', 'IDENTITY.md', 'MEMORY.md', 'USER.md'],
        own: ['SOUL.md', 'AGENTS.md', 'IDENTITY.md', 'USER.md', 'MEMORY.md', 'memory.md'],
        shared: ['automations.json', 'cron/jobs.json'],
        memory: 'memory/',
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
        memory: 'memories/',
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

/** What can be read when it's needed: a file someone chose, or one inside a .zip. */
interface Contents {
    arrayBuffer: () => Promise<ArrayBuffer>;
}

export interface Packed {
    path: string;
    /** None if only its name goes along. */
    file?: Contents;
    /** A link inside a .zip. It goes along as one, so the server can say that it stays behind. */
    isLink?: boolean;
}

export interface Chosen {
    path: string;
    file: Contents;
    isLink?: boolean;
}

/**
 * The files in an app's folder that an import needs. No others leave this computer. They're the ones that
 * `homes.rs` opens, and both go by the cases in `tests/fixtures/import-homes.json`.
 */
export function pickFiles(files: Chosen[], source: Home): Packed[] {
    const { own, shared, memory } = HOMES[source];
    const paths = files
        .map(({ path }) => path)
        .filter(isReal)
        .toSorted(inOrder);
    const whole = new Set<string>();
    const notes = new Set<string>();
    const others = new Set<string>();
    const shelves = new Set<string>();

    const states = source === 'openclaw' ? findStates(paths) : [];
    const agents = settle(findAgents(paths, source), states, new Set(paths));
    const links = files.filter(({ path, isLink }) => isLink && isPart(path, agents, source));
    links.forEach(({ path }) => notes.add(path));

    // The server says when it isn't clear whose routines these are, and what else nobody reads...
    states.forEach((state) => shared.forEach((name) => notes.add(state + name)));
    const looseIn = new Set(agents.flatMap(({ folder }) => [folder, folder + memory]));
    paths
        .filter((path) => isNote(path) && looseIn.has(path.slice(0, -nameOf(path).length)))
        .forEach((path) => notes.add(path));

    for (const { folder, home } of agents) {
        own.forEach((name) => whole.add(folder + name));
        shared.forEach((name) => whole.add(home + name));
        shelves.add(`${folder}skills/`);

        if (source !== 'openclaw') {
            continue;
        }

        shelves.add(`${folder}.agents/skills/`);
        shelves.add(`${home}skills/`);
        RUNTIME.forEach((name) => notes.add(folder + name));

        const start = `${folder}memory/`;
        const all = under(paths, start).filter(
            (path) => path.endsWith('.md') && !isHidden(path, start),
        );
        const isDeeper = (path: string) => path.includes('/', start.length);

        // Those that aren't about one day come first, like on the server...
        all.filter((path) => !isDeeper(path))
            .toSorted((a, b) => compareDays(nameOf(a), nameOf(b)))
            .forEach((path, at) => (at < MAX_DAYS ? whole : notes).add(path));
        all.filter((path) => isDeeper(path) && !path.startsWith('dreaming/', start.length)).forEach(
            (path) => notes.add(path),
        );
    }

    // Agents can share a folder of skills, so each is only gone through once...
    const known = new Set(paths);

    for (const start of shelves) {
        for (const path of under(paths, start)) {
            if (!isHidden(path, start)) {
                (isSkill(path, start, known) ? whole : others).add(path);
            }
        }
    }

    // Notes before what's beside a skill, because there can be thousands of those...
    const isNamed = ({ path }: Chosen, among: Set<string>) => among.has(path) && !whole.has(path);
    const named = [
        ...files.filter((file) => isNamed(file, notes)),
        ...files.filter((file) => isNamed(file, others)),
    ];

    return [
        ...files.filter(({ path }) => whole.has(path)),
        ...named
            .slice(0, MAX_NAMED)
            .map(({ path, isLink }) => (isLink ? { path, isLink } : { path })),
    ];
}

function isReal(path: string): boolean {
    return (
        path.length <= MAX_PATH &&
        new TextEncoder().encode(path).length <= MAX_PATH &&
        path.split('/').length <= MAX_DEPTH + 1
    );
}

/** Whether it could be something someone wrote. */
function isNote(path: string): boolean {
    return /\.(md|txt)$/.test(path) && !nameOf(path).startsWith('.');
}

/** Whether it's a skill of its own, and not an example inside another one. */
function isSkill(path: string, shelf: string, known: Set<string>): boolean {
    const isInside = (folder: string) =>
        folder.length > shelf.length &&
        /\/(references|templates|assets|scripts)\/$/.test(folder) &&
        known.has(folder.replace(/[^/]+\/$/, 'SKILL.md'));

    return (
        path.endsWith('/SKILL.md') &&
        path.length > shelf.length + 'SKILL.md'.length &&
        !foldersAbove(`${path}/`).some(isInside)
    );
}

/** Whether something in a folder is hidden, or inside a hidden one. Some programs put such files beside others. */
function isHidden(path: string, folder: string): boolean {
    return path.includes('/.', folder.length - 1);
}

/** Whether an agent should have a folder at this path. If it's a link, the server says that it stays behind. */
function isPart(path: string, agents: Agent[], source: Home): boolean {
    const name = nameOf(path);
    const above = path.slice(0, path.length - name.length);
    const isIn = (folder: string) => agents.some((agent) => agent.folder === folder);

    if (source === 'hermes') {
        return (
            (['memories', 'profiles', 'skills'].includes(name) && isIn(above)) ||
            (above.endsWith('profiles/') && isIn(above.slice(0, -'profiles/'.length)))
        );
    }

    return (
        (['.agents', 'memory', 'skills'].includes(name) && isIn(above)) ||
        ((name === 'skills' || name.startsWith('workspace')) &&
            agents.some(({ home }) => home === above)) ||
        (name === 'skills' &&
            above.endsWith('.agents/') &&
            isIn(above.slice(0, -'.agents/'.length)))
    );
}

function inOrder(a: string, b: string): number {
    if (a === b) {
        return 0;
    }

    return a < b ? -1 : 1;
}

/** The paths in a folder, from a list that's in order. Going through all of them for each agent takes too long. */
export function under(paths: string[], folder: string): string[] {
    const start = firstWhere(paths, 0, (path) => path >= folder);

    return paths.slice(
        start,
        firstWhere(paths, start, (path) => !path.startsWith(folder)),
    );
}

/** Where something begins to be true, in a list where it stays true from there on. */
function firstWhere(paths: string[], from: number, isTrue: (path: string) => boolean): number {
    let [low, high] = [from, paths.length];

    while (low < high) {
        const middle = (low + high) >> 1;

        if (isTrue(paths[middle] ?? '')) {
            high = middle;
        } else {
            low = middle + 1;
        }
    }

    return low;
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

        // Agents OpenClaw makes itself can be in `agents/ops/workspace`...
        const own =
            source === 'openclaw' ? /^(.*\/|)agents\/[^/]+\/workspace\/$/.exec(folder) : null;

        if (isAgent) {
            const home = own?.[1] ?? foldersAbove(above ?? folder)[0] ?? '';
            agents.set(folder, { folder, home });
        }
    }

    return [...agents.values()];
}

/** OpenClaw's own folders that have routines for its agents, or those with skills if none has. */
function findStates(paths: string[]): string[] {
    const lists = new Set(HOMES.openclaw.shared);
    const withLists = new Set<string>();
    const withSkills = new Set<string>();

    for (const path of paths) {
        const parts = path.split('/');
        const at = parts.findIndex((part) => part === '.openclaw' || part.startsWith('.openclaw-'));

        if (at < 0 || !parts.slice(0, at).every(mayHaveAgents)) {
            continue;
        }

        const rest = parts.slice(at + 1).join('/');
        const folder = path.slice(0, path.length - rest.length);

        if (lists.has(rest)) {
            withLists.add(folder);
        } else if (rest.startsWith('skills/')) {
            withSkills.add(folder);
        }
    }

    return [...(withLists.size > 0 ? withLists : withSkills)];
}

/** An agent can work anywhere, such as in `clawd` beside `.openclaw`. What it shares is still in there. */
function settle(agents: Agent[], states: string[], known: Set<string>): Agent[] {
    const [state] = states;

    if (state === undefined || states.length > 1) {
        return agents;
    }

    return agents.map((agent) => {
        const hasList = HOMES.openclaw.shared.some((name) => known.has(agent.home + name));

        return hasList || agent.folder.startsWith(state) ? agent : { ...agent, home: state };
    });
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

/** How a .zip says that something is a link, in the upper half of its attributes. */
const LINK = 0o120777 * 0x10000;

/** Put files into one .zip as they are, because a server only gets their names without the folders. */
export async function pack(files: Packed[]): Promise<File> {
    const parts: BlobPart[] = [];
    const list: BlobPart[] = [];
    let at = 0;
    let listed = 0;

    for await (const { name, bytes, isLink } of readAll(files)) {
        // A small .zip can hold far more than there's memory for...
        if (at + bytes.length > MAX_BYTES) {
            throw new Refused(
                'There’s more than 10 MB in this folder. Choose the folder of one agent.',
            );
        }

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
            ...long(isLink ? LINK : 0),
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

/** One file after another, so there's never more than one too many in memory. */
async function* readAll(files: Packed[]) {
    for (const file of files) {
        yield read(file);
    }
}

async function read({ path, file, isLink = false }: Packed) {
    return {
        name: new TextEncoder().encode(path),
        isLink,
        bytes: new Uint8Array(file && !isLink ? await file.arrayBuffer() : []),
    };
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

/** Why nothing was sent, in words for whoever chose the files. */
export class Refused extends Error {}

/** One .zip with only what an import needs of these files. */
export async function packUp(files: Chosen[], source: Home): Promise<File> {
    const picked = pickFiles(files, source);
    const refused = refuseFolder(picked, source);

    if (refused) {
        throw new Refused(refused);
    }

    return pack(picked);
}

export function isZip({ name }: { name: string }): boolean {
    return /\.zip$/i.test(name);
}

/** Whether these are backups, which some browsers let people choose where a folder should be. */
export function areBackups(files: File[]): boolean {
    return files.every(
        ({ name, webkitRelativePath }) => !webkitRelativePath && /\.(zip|t?gz)$/i.test(name),
    );
}
