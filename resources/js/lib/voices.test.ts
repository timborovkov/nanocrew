import { expect, test } from 'bun:test';

import { SPEAKER } from '@/lib/aloud.fake';
import { voiceName, whereTextGoes } from '@/lib/voices';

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
