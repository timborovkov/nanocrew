import { expect, test } from 'bun:test';

import { tabTitle } from '@/lib/titles';

test('a tab says the page and then the app', () => {
    expect(tabTitle('Memory', '/settings/memory')).toBe('Memory · Nanocrew');
    expect(tabTitle('Pip', '/nanos/1')).toBe('Pip · Nanocrew');
    expect(tabTitle('', '/')).toBe('Nanocrew');
});

test('a shared page keeps its own title', () => {
    expect(tabTitle('Costs in November', '/p/abc')).toBe('Costs in November');
});
