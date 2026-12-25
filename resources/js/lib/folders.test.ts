import { describe, expect, test } from 'bun:test';

import { areBackups, checksum, pack, pickFiles, refuseFolder, under } from '@/lib/folders';
import type { Home } from '@/lib/folders';

import cases from '../../../tests/fixtures/import-homes.json';

function folder(...paths: string[]) {
    return paths.map((path) => ({ path, file: new Blob([path]) }));
}

describe('what leaves the computer', () => {
    test('is what the server opens, and never a file with keys or chats', () => {
        for (const { source, opened, closed } of cases) {
            const picked = pickFiles(folder(...closed, ...opened), source as Home);
            const sent = picked.filter(({ file }) => file).map(({ path }) => path);

            expect(sent.toSorted()).toEqual(opened.toSorted());
        }
    });

    test('is only the name of what stays behind', () => {
        const picked = pickFiles(
            folder(
                'w/SOUL.md',
                'w/skills/a/run.sh',
                'w/TOOLS.md',
                'w/memory/people/ann.md',
                'w/memory/dreaming/x.md',
                'w/plan.md',
            ),
            'openclaw',
        );

        expect(picked.filter(({ file }) => !file).map(({ path }) => path)).toEqual([
            'w/TOOLS.md',
            'w/memory/people/ann.md',
            'w/plan.md',
            'w/skills/a/run.sh',
        ]);
    });

    test('says where routines are that may be for nobody here', () => {
        const picked = pickFiles(
            folder('clawd/SOUL.md', '.openclaw/automations.json', '.openclaw-work/cron/jobs.json'),
            'openclaw',
        );

        expect(picked.filter(({ file }) => !file).map(({ path }) => path)).toEqual([
            '.openclaw/automations.json',
            '.openclaw-work/cron/jobs.json',
        ]);
    });

    test('is the newest daily notes, and the names of the others', () => {
        const days = Array.from({ length: 31 }, (_, day) => `w/memory/2029-01-${10 + day}.md`);
        const picked = pickFiles(folder('w/SOUL.md', ...days, 'w/memory/people.md'), 'openclaw');
        const sent = picked.filter(({ file }) => file).map(({ path }) => path);

        expect(sent).toHaveLength(31);
        expect(sent).toContain('w/memory/people.md');
        expect(sent).toContain('w/memory/2029-01-40.md');
        expect(picked.filter(({ file }) => !file)).toEqual(
            [{ path: 'w/memory/2029-01-11.md' }, { path: 'w/memory/2029-01-10.md' }].toReversed(),
        );
    });

    test('is nothing at all from another folder', () => {
        const picked = pickFiles(folder('photos/cat.png'), 'hermes');

        expect(picked).toEqual([]);
        expect(refuseFolder(picked, 'hermes')).toContain('.hermes');
        expect(refuseFolder(folder('SOUL.md'), 'openclaw')).toBeUndefined();
        expect(
            refuseFolder(
                Array.from({ length: 10_001 }, () => ({ path: 'a' })),
                'openclaw',
            ),
        ).toContain('too many');
    });

    test('is found without looking at every path for each agent', () => {
        let looked = 0;
        const all = Array.from({ length: 10_000 }, (_, at) => `h/${10_000 + at}/a`);
        const paths = new Proxy(all, {
            get(target, key) {
                looked++;

                return Reflect.get(target, key) as unknown;
            },
        });

        expect(under(paths, 'h/15000/')).toEqual(['h/15000/a']);
        expect(looked).toBeLessThan(100);
    });

    test('is nothing with a path no real file has', () => {
        const picked = pickFiles(
            folder(`${'a/'.repeat(100_000)}SOUL.md`, `${'b'.repeat(1_000)}/SOUL.md`, 'w/SOUL.md'),
            'openclaw',
        );

        expect(picked.map(({ path }) => path)).toEqual(['w/SOUL.md']);
    });

    test('is the name of an agent’s folder that is only a link', () => {
        const links = ['h/workspace-ops', 'h/workspace/memory', 'h/workspace/notes', 'x/skills'];
        const picked = pickFiles(
            [
                ...folder('h/workspace/SOUL.md'),
                ...links.map((path) => ({ path, file: new Blob(), isLink: true })),
            ],
            'openclaw',
        );

        expect(picked.filter(({ isLink }) => isLink).map(({ path }) => path)).toEqual([
            'h/workspace-ops',
            'h/workspace/memory',
        ]);
    });

    test('is a backup as it is', () => {
        expect(areBackups([new File([''], 'old.tar.gz')])).toBe(true);
        expect(areBackups([new File([''], 'SOUL.md')])).toBe(false);
    });
});

describe('packing', () => {
    test('has the checksum everyone else gets', () => {
        expect(checksum(new TextEncoder().encode('123456789'))).toBe(0xcbf43926);
    });

    test('says how many files there are, and where the list starts', async () => {
        const packed = await pack([{ path: 'é/a.md', file: new Blob(['hello']) }, { path: 'b' }]);
        const view = new DataView(await packed.arrayBuffer());
        const end = view.byteLength - 22;

        expect(view.getUint32(end, true)).toBe(0x06054b50);
        expect(view.getUint16(end + 10, true)).toBe(2);
        expect(view.getUint32(view.getUint32(end + 16, true), true)).toBe(0x02014b50);
    });
});
