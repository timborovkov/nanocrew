import { expect, test } from 'bun:test';

import { crumbs, fileSize, fileUrl, joinPath, looksLikeImage, uploadProblem } from '@/lib/files';

test('paths join and split again', () => {
    expect(joinPath('', 'a')).toBe('a');
    expect(joinPath('a/b', 'c')).toBe('a/b/c');
    expect(crumbs('a/b')).toEqual([
        { name: 'workspace', path: '' },
        { name: 'a', path: 'a' },
        { name: 'b', path: 'a/b' },
    ]);
});

test('sizes are short', () => {
    expect([0, 1023, 1536, 25 * 1024 * 1024].map(fileSize)).toEqual([
        '0 B',
        '1023 B',
        '1.5 KB',
        '25 MB',
    ]);
});

test('odd names stay inside the address', () => {
    expect(fileUrl(1, 'a&b=c#d.png', '/image')).toBe('/nanos/1/files/image?path=a%26b%3Dc%23d.png');
});

test('an SVG is never shown as an image', () => {
    expect(['a.PNG', 'a.webp', 'a.svg', 'png'].map(looksLikeImage)).toEqual([
        true,
        true,
        false,
        false,
    ]);
});

test('uploadProblem speaks up over the limit', () => {
    expect(uploadProblem({ size: 25 * 1024 * 1024 })).toBeNull();
    expect(uploadProblem({ size: 25 * 1024 * 1024 + 1 })).toContain('25 MB');
});
