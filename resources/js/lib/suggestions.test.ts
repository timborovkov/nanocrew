import { expect, test } from 'bun:test';

import { STARTERS } from '@/lib/starters';
import { canFill, shownSuggestion, suggestionsFor } from '@/lib/suggestions';

test('every starter has its own first messages, and any other nano the general ones', () => {
    const general = suggestionsFor('Beekeeper');

    for (const { role } of STARTERS) {
        const own = suggestionsFor(role);

        expect(own.length).toBeGreaterThanOrEqual(2);
        expect(own === general).toBe(role === '');
    }

    expect(suggestionsFor(' editor ')).toBe(suggestionsFor('Editor'));
});

test('one that someone has to finish says so', () => {
    expect(shownSuggestion('Turn this into a note: ')).toBe('Turn this into a note…');
    expect(shownSuggestion('Say hello.')).toBe('Say hello.');
});

test('what someone wrote is never replaced', () => {
    const suggestions = suggestionsFor('Editor');
    const [first = ''] = suggestions;

    expect(canFill('', suggestions)).toBe(true);
    expect(canFill(first, suggestions)).toBe(true);
    expect(canFill(`${first}my text`, suggestions)).toBe(false);
    expect(canFill('Hello', suggestions)).toBe(false);
});
