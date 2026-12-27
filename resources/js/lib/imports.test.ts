import { HttpResponseError } from '@inertiajs/core';
import { describe, expect, test } from 'bun:test';

import {
    choose,
    chooseAll,
    explainFailure,
    explainUnread,
    listChosen,
    memorySize,
    readAlready,
    refuseFiles,
    startOf,
    startedBy,
    toDoText,
    whatItHas,
    whyNoGroup,
} from '@/lib/imports';
import type { ImportPreview, NewBot, NewRoutine } from '@/lib/imports';

function bot(id: string, fields: Partial<NewBot> = {}): NewBot {
    return {
        id,
        name: id,
        role: '',
        introduction: '',
        job: '',
        look: null,
        memories: [{ id: `${id}.m0`, text: 'Tea 🫖' }],
        skills: [],
        routines: [],
        to_do: [],
        left_out: [],
        secrets: [],
        ...fields,
    };
}

const preview: ImportPreview = {
    bots: [bot('b0'), bot('b1')],
    groups: [{ id: 'g0', name: 'Paper', members: ['b0', 'b1'], missing: 0 }],
    skipped: [],
    had_hidden: false,
    secrets: [],
    already: [],
    seen: '',
    key: '',
};

describe('what comes over', () => {
    test('a bot with long instructions waits until they were opened', () => {
        const long = {
            ...preview,
            bots: [bot('b0', { job: 'Be kind.' }), bot('b1', { job: 'a\n'.repeat(30) })],
        };

        expect([...readAlready(long)]).toEqual(['b0']);
        expect(chooseAll(long).has('b1')).toBe(false);
        expect(startOf('a'.repeat(600))).toBeUndefined();
        expect(startOf('é'.repeat(601))).toBe('é'.repeat(600));
        expect(startOf('a\n'.repeat(12))).toBe(Array(12).fill('a').join('\n'));
    });

    test('everything is ticked, except bots that are here already', () => {
        expect(listChosen(preview, chooseAll(preview))).toBe('b0,b0.m0,b1,b1.m0,g0');

        const again = { ...preview, already: ['b0'] };
        expect(listChosen(again, chooseAll(again))).toBe('b1,b1.m0');
    });

    test('nothing comes from a bot that stays behind, and no group without all its bots', () => {
        const chosen = choose(chooseAll(preview), ['b1', 'b0.m0'], false);

        expect(listChosen(preview, chosen)).toBe('b0');
        expect(whyNoGroup(preview.groups[0]!, chosen)).toBe('Tick all of its bots first.');
        expect(listChosen(preview, choose(chosen, ['b1'], true))).toBe('b0,b1,b1.m0,g0');
    });

    test('groups have the sizes they have everywhere', () => {
        const group = (size: number) => ({
            id: 'g',
            name: '',
            members: Array.from({ length: size }, (_, index) => `b${index}`),
            missing: 0,
        });
        const all = new Set(group(11).members);

        expect(whyNoGroup(group(1), all)).toContain('fewer than 2');
        expect(whyNoGroup(group(10), all)).toBeUndefined();
        expect(whyNoGroup(group(11), all)).toContain('up to 10');
    });

    test('counts memory the way the server does', () => {
        expect(memorySize(bot('b0'), new Set(['b0.m0']))).toBe(5);
        expect(memorySize(bot('b0'), new Set())).toBe(0);
    });
});

describe('files', () => {
    test('are refused before they are sent', () => {
        const megabytes = (size: number) => ({ size: size * 1024 * 1024 });

        expect(refuseFiles([megabytes(10)])).toBeUndefined();
        expect(refuseFiles([megabytes(11)])).toContain('Each file');
        expect(refuseFiles([megabytes(9), megabytes(9), megabytes(9)])).toContain('together');
        expect(refuseFiles(Array.from({ length: 21 }, () => megabytes(0)))).toContain('20 files');
    });
});

describe('failures', () => {
    test('say what happened', () => {
        const answer = (status: number) =>
            new HttpResponseError('', { status, data: '', headers: {} }, '/import');

        expect(explainFailure(new TypeError('offline'))).toContain('connection');
        expect(explainFailure(answer(500))).toContain('on the server');
        expect(explainFailure(answer(404))).toContain('space');
        expect(explainFailure(answer(422))).toBeUndefined();
        expect(explainUnread(answer(422))).toBeUndefined();
        expect(explainUnread(answer(429))).toContain('a minute');
        expect(explainUnread(new TypeError('offline'))).toContain('connection');
    });
});

describe('in words', () => {
    const routine: NewRoutine = {
        id: 'r',
        name: '',
        instruction: '',
        when: [],
        webhook: false,
        github: [],
        only_when: [],
        skills: [],
        to_do: [],
    };

    test('says everything that starts a routine', () => {
        const both: NewRoutine = {
            ...routine,
            webhook: true,
            github: ['push'],
            when: [{ kind: 'interval', minutes: 5 }] as NewRoutine['when'],
        };

        expect(startedBy(both)).toMatch(/5 minutes.*webhook.*GitHub/);
        expect(startedBy(routine)).toContain('Nothing');
    });

    test('says what a bot has', () => {
        expect(whatItHas(bot('b0'))).toBe('1 memory');
        expect(whatItHas(bot('b0', { memories: [] }))).toBe('Only its instructions');
        expect(whatItHas(bot('b0', { routines: [routine, routine] }))).toBe('1 memory, 2 routines');
    });

    test('says what starts a routine', () => {
        expect(startedBy(routine)).toBe('Nothing starts it by itself yet');
        expect(startedBy({ ...routine, webhook: true })).toBe('Started by a webhook');
        expect(startedBy({ ...routine, github: ['push', 'issues'] })).toBe(
            'Started by GitHub: pushes, issues',
        );
    });

    test('lists what is left to do for each nano that has something', () => {
        const made = (name: string, to_do: string[]) => ({
            key: name,
            name,
            id: 1,
            problem: null,
            to_do,
        });

        expect(toDoText({ nanos: [made('Ann', ['A', 'B']), made('Ben', [])], groups: [] })).toBe(
            'Ann\n- A\n- B',
        );
    });
});
