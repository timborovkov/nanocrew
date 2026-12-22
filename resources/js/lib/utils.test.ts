import { expect, test } from 'bun:test';

import { cn } from '@/lib/utils';

test('a text size and a text colour both stay', () => {
    expect(cn('text-body-sm', 'text-muted-foreground')).toBe('text-body-sm text-muted-foreground');
});

test('the last text size wins', () => {
    expect(cn('text-heading3 font-medium', 'text-body-lg')).toBe('font-medium text-body-lg');
});
