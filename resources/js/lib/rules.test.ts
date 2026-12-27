import { expect, test } from 'bun:test';
import { readdirSync, readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';

const ROOT = join(import.meta.dir, '../../..');
const FOLDER = join(ROOT, 'docs/rules');
const files = readdirSync(FOLDER);
const read = (path: string) => readFileSync(path, 'utf8');

test('AGENTS.md names every file with rules', () => {
    const agents = read(join(ROOT, 'AGENTS.md'));

    expect(files.filter((file) => !agents.includes(`(docs/rules/${file})`))).toEqual([]);
});

test('every file with rules is for code that is there', () => {
    const lost = files.flatMap((file) => {
        const patterns = [...read(join(FOLDER, file)).matchAll(/^ {4}- '(.+)'$/gm)];

        expect(patterns.length).toBeGreaterThan(0);

        return patterns
            .flatMap(([, pattern = '']) => spelledOut(pattern))
            .filter((path) => [...new Bun.Glob(path).scanSync({ cwd: ROOT })].length === 0);
    });

    expect(lost).toEqual([]);
});

test('links between the rules lead somewhere', async () => {
    const lost = await Promise.all(
        files.flatMap((file) =>
            [...read(join(FOLDER, file)).matchAll(/\]\((?!https?:)([^)#]+)/g)].map(
                async ([, link = '']) => {
                    const path = join(dirname(join(FOLDER, file)), link);

                    return (await Bun.file(path).exists()) ? [] : [`${file}: ${link}`];
                },
            ),
        ),
    );

    expect(lost.flat()).toEqual([]);
});

/** A pattern with names in braces, once for each of them. */
function spelledOut(pattern: string): string[] {
    const [whole, names] = /\{([^}]*)\}/.exec(pattern) ?? [];

    return whole && names
        ? names.split(',').flatMap((name) => spelledOut(pattern.replace(whole, name)))
        : [pattern];
}
