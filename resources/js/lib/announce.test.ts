import { expect, test } from 'bun:test';

import { spoken } from '@/lib/announce';

test('an answer is said by name and without its marks', () => {
    expect(spoken({ key: '1', name: 'Pip', text: '## Done\n\nIt has **two** parts.' })).toBe(
        'Pip: Done It has two parts.',
    );
});

test('a long answer ends after a whole word', () => {
    const said = spoken({ key: '1', name: 'Pip', text: 'word '.repeat(300) });

    expect(said.length).toBeLessThan(520);
    expect(said.endsWith('word…')).toBe(true);
});
