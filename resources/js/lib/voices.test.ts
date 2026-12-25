import { expect, test } from 'bun:test';

import { SPEAKER } from '@/lib/aloud.fake';
import { keepVoices, voiceName, whereTextGoes } from '@/lib/voices';

test('it says who gets the text and what that costs', () => {
    const said = whereTextGoes(SPEAKER);
    expect(said).toContain('OpenRouter');
    expect(said).toContain('two cents a minute on your account');
    expect(whereTextGoes({ ...SPEAKER, connection_id: null })).toContain('the server’s key');
});

test('it only names a price it knows', () => {
    expect(whereTextGoes({ ...SPEAKER, model: 'maker/voice' })).toContain('OpenRouter lists');

    const own = { ...SPEAKER, is_elsewhere: true, label: 'voice.test', name: 'kokoro' };
    expect(whereTextGoes(own)).toBe('The text goes to kokoro on voice.test.');
});

test('a plain name starts with a capital letter', () => {
    expect(voiceName('eve')).toBe('Eve');
    expect(voiceName('af_heart')).toBe('af_heart');
});

test('a model keeps its voices when a save answers without them', () => {
    const known = { model: 'gemini', voices: ['Kore', 'Charon'] };

    expect(keepVoices(known, 'gemini', undefined)).toEqual(known);
    expect(keepVoices(known, 'gemini', ['Puck']).voices).toEqual(['Puck']);
    // One that's empty means that only its owner knows them...
    expect(keepVoices(known, 'gemini', []).voices).toEqual([]);
    // Another model has others.
    expect(keepVoices(known, 'grok', undefined).voices).toBeUndefined();
});
