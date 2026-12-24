import type { Source } from '@/lib/imports';

/** Notes of single days that go along, for each agent. The server has the same limit, in `homes.rs`. */
const MAX_DAYS = 30;
/** How many files are only named, so the page can say that they stay behind. */
const MAX_NAMED = 2_000;

const KNOWN = new Set([
    'SOUL.md',
    'AGENTS.md',
    'IDENTITY.md',
    'USER.md',
    'MEMORY.md',
    'HERMES.md',
    '.hermes.md',
    'TOOLS.md',
    'HEARTBEAT.md',
    'BOOT.md',
    'SKILL.md',
    'automations.json',
]);
const MAY_BE_HIDDEN = new Set(['.openclaw', '.hermes', '.hermes.md', '.bundled_manifest']);
const ELSEWHERE = new Set(['node_modules', 'sessions', '__MACOSX']);

export interface Packed {
    path: string;
    /** None if only its name goes along. */
    file?: Blob;
}

/** The files in an app's folder that an import needs. No others leave this computer. */
export function pickFiles(files: { path: string; file: Blob }[]): Packed[] {
    const inside = files.filter(({ path }) =>
        path
            .split('/')
            .every(
                (part) =>
                    !ELSEWHERE.has(part) && (!part.startsWith('.') || MAY_BE_HIDDEN.has(part)),
            ),
    );
    const whole = inside.filter(({ path }) => {
        const name = path.slice(path.lastIndexOf('/') + 1);

        return (
            KNOWN.has(name) ||
            path.endsWith('/skills/.bundled_manifest') ||
            path.endsWith('/cron/jobs.json')
        );
    });
    const sent = new Set(whole);
    const days = Map.groupBy(
        inside.filter((file) => !sent.has(file) && /\/memory\/[^/]+\.md$/.test(file.path)),
        ({ path }) => path.slice(0, path.lastIndexOf('/')),
    );
    const newest: Packed[] = [];
    const named: Packed[] = inside
        .filter((file) => !sent.has(file) && file.path.includes('/skills/'))
        .map(({ path }) => ({ path }));

    for (const notes of days.values()) {
        // Those that aren't about one day come first, like on the server...
        const order = notes.toSorted((a, b) => compareDays(nameOf(a.path), nameOf(b.path)));
        newest.push(...order.slice(0, MAX_DAYS));
        named.push(...order.slice(MAX_DAYS).map(({ path }) => ({ path })));
    }

    return [...whole, ...newest, ...named.slice(0, MAX_NAMED)];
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
export function refuseFolder(files: Packed[], source: Source): string | undefined {
    if (files.some(({ file }) => file)) {
        return undefined;
    }

    return source === 'hermes'
        ? 'There’s no Hermes agent in this folder. It’s usually called .hermes.'
        : 'There’s no OpenClaw agent in this folder. It’s usually called .openclaw.';
}
