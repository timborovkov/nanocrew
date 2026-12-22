import { expect, test } from 'bun:test';

import { reveal } from '@/lib/reveal';

import cases from '../../../tests/fixtures/hidden-characters.json';

test.each(cases)('spells out only what hides something: %j', (text = '', revealed = '') => {
    expect(reveal(text)).toBe(revealed);
});
