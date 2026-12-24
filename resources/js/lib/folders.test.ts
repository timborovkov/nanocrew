import { describe, expect, test } from 'bun:test';

import { checksum, pack, pickFiles, refuseFolder } from '@/lib/folders';

function folder(...paths: string[]) {
    return paths.map((path) => ({ path, file: new Blob([path]) }));
}

describe('what leaves the computer', () => {
    test('is never a file with keys or chats', () => {
        const picked = pickFiles(
            folder(
                '.openclaw/openclaw.json',
                '.openclaw/.env',
                '.openclaw/credentials/oauth.json',
                '.openclaw/agents/main/sessions/SOUL.md',
                '.openclaw/workspace/SOUL.md',
                '.openclaw/workspace/notes/plan.md',
                '.openclaw/workspace/.git/AGENTS.md',
                '.openclaw/cron/jobs.json',
                '.hermes/config.yaml',
                '.hermes/auth.json',
                '.hermes/skills/.bundled_manifest',
                '.hermes/memories/USER.md',
            ),
        );

        expect(picked.map(({ path }) => path)).toEqual([
            '.openclaw/workspace/SOUL.md',
            '.openclaw/cron/jobs.json',
            '.hermes/skills/.bundled_manifest',
            '.hermes/memories/USER.md',
        ]);
    });

    test('is only the name of what a skill has besides', () => {
        const picked = pickFiles(folder('w/skills/a/SKILL.md', 'w/skills/a/run.sh'));

        expect(picked.map(({ path, file }) => [path, Boolean(file)])).toEqual([
            ['w/skills/a/SKILL.md', true],
            ['w/skills/a/run.sh', false],
        ]);
    });

    test('is the newest daily notes, and the names of the others', () => {
        const days = Array.from({ length: 31 }, (_, day) => `w/memory/2029-01-${10 + day}.md`);
        const picked = pickFiles(folder(...days, 'w/memory/people.md'));

        expect(picked.filter(({ file }) => file)).toHaveLength(30);
        expect(picked[0]?.path).toBe('w/memory/people.md');
        expect(picked[1]?.path).toBe('w/memory/2029-01-40.md');
        expect(picked.at(-1)).toEqual({ path: 'w/memory/2029-01-10.md' });
    });

    test('is nothing at all from another folder', () => {
        const picked = pickFiles(folder('photos/cat.png'));

        expect(picked).toEqual([]);
        expect(refuseFolder(picked, 'hermes')).toContain('.hermes');
        expect(refuseFolder(folder('SOUL.md'), 'openclaw')).toBeUndefined();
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
