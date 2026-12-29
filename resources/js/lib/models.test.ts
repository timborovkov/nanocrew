import { describe, expect, test } from 'bun:test';

import { effortOfAll, hasModel, sections, summaryChoices, summaryHint } from '@/lib/models';
import type { ModelGroup } from '@/lib/types';

const group = (id: number, ...models: string[]): ModelGroup => ({
    connection_id: id,
    label: `Provider ${id}`,
    models: models.map((model) => ({ id: model, name: model.toUpperCase() })),
});

const keys = (groups: ModelGroup[], query: string) =>
    sections(groups, 'Main model', query).flatMap(({ items }) => items.map(({ key }) => key));

describe('sections', () => {
    test('starts with the default, then everything on offer', () => {
        expect(keys([group(1, 'a'), group(2, 'b')], '')).toEqual(['default', '1:a', '2:b']);
    });

    test('offers the server’s model by name where it has to be picked', () => {
        const [first] = sections([], 'None', '', 'big-one');

        expect(first?.items.map(({ key, model }) => [key, model])).toEqual([
            ['default', null],
            ['server:big-one', 'big-one'],
        ]);
    });

    test('finds a model by words in any order', () => {
        expect(keys([group(1, 'big-fast-one', 'big-slow-one')], 'FAST big')).toEqual([
            '1:big-fast-one',
        ]);
    });

    test('offers a typed ID to each connection that does not list it', () => {
        expect(keys([group(1, 'new', 'new-mini'), group(2)], 'new')).toEqual([
            '1:new',
            '1:new-mini',
            '2:new',
        ]);
    });

    test('says how many models are left out', () => {
        const many = group(1, ...Array.from({ length: 60 }, (_, index) => `m${index}`));

        expect(sections([many], 'Main model', '').map(({ more }) => more)).toEqual([0, 10]);
    });
});

test('a nano with its own model needs no main one', () => {
    const none = {
        connection_id: null,
        name: null,
        server: null,
        server_is_closed: false,
        effort: null,
    };
    const nano = {
        id: 1,
        name: 'Pip',
        job: '',
        role: '',
        introduction: '',
        written_by_nano: null,
        text_version: '',
        manages: true,
        mail: null,
        color: '#4a5fd0',
        picture: null,
        glyph: 1,
        archived_at: null,
        approval_mode: null,
        notify: 'everything' as const,
        model_connection_id: 1,
        model_name: 'm',
        effort: null,
        voice: null,
        voice_model: null,
        reads_aloud: false,
        spending_limit: null,
    };

    expect(hasModel(none)).toBe(false);
    expect(hasModel(none, nano)).toBe(true);
});

test('a nano says how much it thinks without an effort of its own', () => {
    const main = {
        connection_id: 1,
        name: 'm',
        server: null,
        server_is_closed: false,
        effort: null,
    };

    expect(effortOfAll(main)).toBe('Same as my account (The model’s own default)');
    expect(effortOfAll({ ...main, effort: 'high' })).toBe('Same as my account (High)');
});

test('says when a long chat is summed up', () => {
    const points = [
        { at: null, tokens: 300_000 },
        { at: 50, tokens: 499_600 },
    ];

    expect(summaryChoices({ at: null, points }).map(({ label }) => label)).toEqual([
        'Automatic',
        '50% of what the model can read',
    ]);
    expect(summaryHint({ at: null, points })).toContain('about 300k tokens');
    expect(summaryHint({ at: 50, points })).toContain('about 500k tokens');
});
