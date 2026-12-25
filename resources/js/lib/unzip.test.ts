import { expect, test } from 'bun:test';
import { deflateRawSync } from 'node:zlib';

import { Refused, checksum, pack, packUp } from '@/lib/folders';
import { unzip } from '@/lib/unzip';

/** One file, packed as most programs do it. */
function zipOf(
    path: string,
    text: string,
    { bits = 0, method = 8, copies = 1, count = 1, sum = 0 } = {},
): Blob {
    const name = new TextEncoder().encode(path);
    const bytes = new TextEncoder().encode(text);
    const packed = new Uint8Array(deflateRawSync(bytes));
    const shared = new DataView(new ArrayBuffer(26));
    [20, bits, method, 0, 0].forEach((value, at) => shared.setUint16(at * 2, value, true));
    [checksum(bytes) + sum, packed.length, bytes.length].forEach((value, at) =>
        shared.setUint32(10 + at * 4, value, true),
    );
    shared.setUint16(22, name.length, true);
    const list = new DataView(new ArrayBuffer(46));
    list.setUint32(0, 0x02014b50, true);
    new Uint8Array(list.buffer).set(new Uint8Array(shared.buffer), 6);
    const end = new DataView(new ArrayBuffer(22));
    end.setUint32(0, 0x06054b50, true);
    end.setUint16(10, count, true);
    end.setUint32(12, (46 + name.length) * copies, true);
    end.setUint32(16, 30 + name.length + packed.length, true);

    return new Blob([
        new Uint8Array([0x50, 0x4b, 3, 4]),
        shared.buffer,
        name,
        packed,
        ...Array.from({ length: copies }, () => [list.buffer, name]).flat(),
        end.buffer,
        'a note',
    ]);
}

async function textOf(zip: Blob): Promise<string[][]> {
    return Promise.all(
        (await unzip(zip)).map(async ({ path, file }) => [
            path,
            new TextDecoder().decode(await file.arrayBuffer()),
        ]),
    );
}

test('reads what other programs packed', async () => {
    expect(await textOf(zipOf('./é/SOUL.md', 'Be kind. '.repeat(50)))).toEqual([
        ['é/SOUL.md', 'Be kind. '.repeat(50)],
    ]);
    expect(await textOf(zipOf('.\\w\\SOUL.md', 'x'))).toEqual([['w/SOUL.md', 'x']]);
});

test('only what an import needs is sent from a backup', async () => {
    const backup = await pack(
        ['.hermes/SOUL.md', '.hermes/.env', '.hermes/sessions/1.json'].map((path) => ({
            path,
            file: new Blob([`in ${path}`]),
        })),
    );
    const sent = await packUp(await unzip(backup), 'hermes');

    expect(await textOf(sent)).toEqual([['.hermes/SOUL.md', 'in .hermes/SOUL.md']]);
    await expect(packUp(await unzip(zipOf('cat.png', 'x')), 'hermes')).rejects.toBeInstanceOf(
        Refused,
    );
});

test('a link stays one, without what is in it', async () => {
    const backup = await pack([{ path: 'w/SOUL.md', file: new Blob(['secret']), isLink: true }]);
    const [link] = await unzip(await packUp(await unzip(backup), 'openclaw'));

    expect(link).toMatchObject({ path: 'w/SOUL.md', isLink: true });
    expect((await link?.file.arrayBuffer())?.byteLength).toBe(0);
});

test('refuses what it cannot read', async () => {
    const whole = zipOf('a.md', 'hello');
    const contents = async (zip: Blob) => (await unzip(zip))[0]?.file.arrayBuffer();

    await expect(unzip(new Blob(['no']))).rejects.toThrow();
    await expect(unzip(whole.slice(40))).rejects.toThrow();
    await expect(contents(zipOf('a.md', 'hello', { bits: 1 }))).rejects.toThrow();
    await expect(contents(zipOf('a.md', 'hello', { method: 9 }))).rejects.toThrow();
    await expect(contents(zipOf('a.md', 'hello', { sum: 1 }))).rejects.toThrow();
    await expect(contents(zipOf('a.md', 'x'.repeat(10 * 1024 * 1024 + 1)))).rejects.toThrow();
});

test('refuses a list with other files than it says, or files that share their bytes', async () => {
    await expect(unzip(zipOf('a.md', 'hello', { copies: 2 }))).rejects.toThrow();
    await expect(
        unzip(zipOf('a.md', 'x'.repeat(99_999), { copies: 100, count: 100 })),
    ).rejects.toThrow();
});

test('stops unpacking once it is more than can be sent', async () => {
    let read = 0;
    const files = Array.from({ length: 50 }, (_, at) => ({
        path: `w/skills/s${at}/SKILL.md`,
        file: {
            arrayBuffer: () => {
                read++;

                return Promise.resolve(new ArrayBuffer(4 * 1024 * 1024));
            },
        },
    }));

    await expect(
        packUp([{ path: 'w/SOUL.md', file: new Blob(['x']) }, ...files], 'openclaw'),
    ).rejects.toBeInstanceOf(Refused);
    expect(read).toBe(3);
});
