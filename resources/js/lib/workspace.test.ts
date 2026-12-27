import { expect, test } from 'bun:test';

import {
    crumbs,
    fileUrl,
    joinPath,
    looksLikeImage,
    looksLikeVideo,
    uploadProblem,
} from '@/lib/workspace';

test('paths join and split again', () => {
    expect(joinPath('', 'a')).toBe('a');
    expect(joinPath('a/b', 'c')).toBe('a/b/c');
    expect(crumbs('a/b')).toEqual([
        { name: 'workspace', path: '' },
        { name: 'a', path: 'a' },
        { name: 'b', path: 'a/b' },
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

test('uploadProblem names the file over the limit', () => {
    const limit = 25 * 1024 * 1024;

    expect(uploadProblem([{ name: 'fits', size: limit }])).toBeUndefined();
    expect(
        uploadProblem([
            { name: 'fits', size: limit },
            { name: 'film.mp4', size: limit + 1 },
        ]),
    ).toContain('film.mp4 is too big');
});

test('videos are known by their names', () => {
    expect(['a.MP4', 'b/c.webm', 'mp4', 'a.mp4.txt'].map(looksLikeVideo)).toEqual([
        true,
        true,
        false,
        false,
    ]);
});
