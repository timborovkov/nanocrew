import { expect, test } from 'bun:test';

import { reportLink } from '@/lib/report';

const root = `${import.meta.dir}/../../..`;

test('the link fills in a field that the form has', async () => {
    const link = new URL(reportLink('0.1.0'));
    const form = await Bun.file(
        `${root}/.github/ISSUE_TEMPLATE/${link.searchParams.get('template')}`,
    ).text();

    expect([...link.searchParams.keys()]).toEqual(['template', 'setup']);
    expect(link.searchParams.get('setup')).toBe('Nanocrew 0.1.0');
    expect(form).toContain('id: setup');
});
