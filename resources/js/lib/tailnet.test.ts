import { expect, test } from 'bun:test';

import { aboutTailnet } from '@/lib/tailnet';

test('a connected computer says what it’s called in the network', () => {
    expect(aboutTailnet({ state: 'on', name: 'nano-ada' }, 'Ada')).toBe('Connected as nano-ada.');
    expect(aboutTailnet({ state: 'on', name: '' }, 'Ada')).toBe('Connected.');
});

test('one that was removed there asks for a new key', () => {
    expect(aboutTailnet({ state: 'lost' }, 'Ada')).toContain('new key');
});
