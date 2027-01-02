import { expect, test } from 'bun:test';

import { languagesToAdd, named, withAdded, withoutRemoved } from '@/lib/languages';
import type { LanguagePack } from '@/lib/types';

function pack(name: string, languages: string[], is_added = false): LanguagePack {
    return { name, languages, megabytes: 33, is_built_in: false, is_added, progress: null };
}

const german = pack('fr-de', ['French', 'German']);
const packs = [
    pack('en-ru-uk', ['English', 'Russian', 'Ukrainian'], true),
    german,
    pack('ar', ['Arabic']),
];

test('each language that is missing has a row of its own', () => {
    expect(languagesToAdd(packs, '').map(({ name }) => name)).toEqual([
        'Arabic',
        'French',
        'German',
    ]);
    expect(languagesToAdd(packs, ' GER ')).toEqual([
        { name: 'German', pack: german, others: ['French'] },
    ]);
    expect(languagesToAdd(packs, 'English')).toEqual([]);
});

test('languages of one file come and go together', () => {
    const added = withAdded(packs, 'fr-de');

    expect(added[1]).toMatchObject({ is_added: true, progress: { percent: 0 } });
    expect(languagesToAdd(added, '').map(({ name }) => name)).toEqual(['Arabic']);
    expect(withoutRemoved(added, 'fr-de')).toEqual(packs);
});

test('names read like a sentence', () => {
    expect(named(['French'])).toBe('French');
    expect(named(['English', 'Russian', 'Ukrainian'])).toBe('English, Russian and Ukrainian');
});
