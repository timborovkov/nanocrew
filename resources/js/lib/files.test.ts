import { describe, expect, test } from 'bun:test';

import { choose, fileSize, fit, hasLongLines, isAnimatedPng, whatIsMissing } from '@/lib/files';

const file = (name: string, bytes = 1) => new File([new Uint8Array(bytes)], name);

describe('choose', () => {
    test('takes files up to the limit', () => {
        const { files, problem } = choose([file('a'), file('b')], 2);

        expect(files).toHaveLength(2);
        expect(problem).toBeUndefined();
    });

    test('says why some were left out', () => {
        const many = choose([file('a'), file('b')], 3);
        const big = choose([file('big', 10 * 1024 * 1024 + 1), file('b')], 0);

        expect(many.files.map(({ name }) => name)).toEqual(['a']);
        expect(many.problem).toContain('4 files');
        expect(big.files.map(({ name }) => name)).toEqual(['b']);
        expect(big.problem).toContain('10 MB');
    });
});

test('fileSize is short', () => {
    expect([12, 1536, 2048, 1_600_000, 25 * 1024 * 1024, 3 * 1024 ** 3].map(fileSize)).toEqual([
        '12 B',
        '1.5 KB',
        '2 KB',
        '1.5 MB',
        '25 MB',
        '3 GB',
    ]);
});

test('isAnimatedPng looks before the picture', async () => {
    expect(await isAnimatedPng(new File(['PNG IHDR acTL IDAT'], 'a.png'))).toBe(true);
    expect(await isAnimatedPng(new File(['PNG IHDR IDAT acTL'], 'a.png'))).toBe(false);
});

test('fit keeps the shape and never draws nothing', () => {
    expect(fit({ width: 1600, height: 900 })).toEqual({ width: 1600, height: 900 });
    expect(fit({ width: 3000, height: 4000 })).toEqual({ width: 1200, height: 1600 });
    expect(fit({ width: 40_000, height: 2 })).toEqual({ width: 1600, height: 1 });
});

test('only code and tables have long lines', () => {
    const names = ['notes.txt', 'plan.MD', 'LICENSE', 'main.rs', 'data.csv', 'Dockerfile'];

    expect(names.filter(hasLongLines)).toEqual(['main.rs', 'data.csv', 'Dockerfile']);
});

describe('whatIsMissing', () => {
    const pdf = { kind: 'pdf', pages: [0.7, 0.7], is_cut: true, has_more_pages: false } as const;

    test('goes by what of a PDF is in sight', () => {
        expect(whatIsMissing({ ...pdf, pages: [...pdf.pages] }, false)).toBeNull();
        expect(whatIsMissing({ ...pdf, pages: [...pdf.pages] }, true)).toContain('only the start');
        expect(
            whatIsMissing({ ...pdf, pages: [...pdf.pages], has_more_pages: true }, false),
        ).toContain('first 2 pages');
        expect(whatIsMissing({ ...pdf, pages: [] }, false)).toContain('the start of the text');
    });

    test('says when any other file goes on', () => {
        const text = { kind: 'text', pages: [], is_cut: true, has_more_pages: false } as const;

        expect(whatIsMissing({ ...text, pages: [] }, false)).toContain('only the start');
        expect(whatIsMissing({ ...text, pages: [], is_cut: false }, false)).toBeNull();
    });
});
