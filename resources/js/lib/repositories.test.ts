import { expect, test } from 'bun:test';

import { repositoryHint, repositoryOf, repositoryOptions } from '@/lib/repositories';

const shop = { name: 'mara/shop', private: true };
const site = { name: 'mara/site', private: false };

test('repositoryOf takes a name or an address', () => {
    for (const typed of [
        'mara/shop',
        ' https://github.com/mara/shop/ ',
        'github.com/mara/shop',
        'https://github.com/mara/shop.git',
    ]) {
        expect(repositoryOf(typed)).toBe('mara/shop');
    }

    for (const typed of ['', 'shop', 'mara/', 'mara/shop/tree/main', 'https://example.com/a/b']) {
        expect(repositoryOf(typed)).toBeUndefined();
    }
});

test('repositoryOptions finds their own, and offers any other by its full name', () => {
    const known = [shop, site];
    const names = (query: string) =>
        repositoryOptions(known, query).options.map(({ name, other }) => [name, other]);

    expect(names('')).toEqual([
        ['mara/shop', undefined],
        ['mara/site', undefined],
    ]);
    expect(names('SHO')).toEqual([['mara/shop', undefined]]);
    expect(names('https://github.com/Mara/Shop')).toEqual([['mara/shop', undefined]]);
    expect(names('laravel/framework')).toEqual([['laravel/framework', true]]);
    expect(names('laravel')).toEqual([]);

    const many = Array.from({ length: 130 }, (_, at) => ({ name: `mara/a${at}`, private: false }));
    expect(repositoryOptions(many, '').more).toBe(30);
});

test('repositoryHint says when agents can’t get a private one', () => {
    const found = { state: 'found' as const, repositories: [shop, site], on_computers: false };

    expect(repositoryHint('mara/shop', found)).toContain('private');
    expect(repositoryHint('mara/site', found)).toBeUndefined();
    expect(repositoryHint('mara/shop', { ...found, on_computers: true })).toBeUndefined();
    expect(repositoryHint('mara/shop', undefined)).toBeUndefined();
});
