import { describe, expect, spyOn, test } from 'bun:test';

import { finishedLines, languageOf } from '@/lib/highlight';
import { MOST_PIECES, prepare, tokenize } from '@/lib/highlighter';
import type { Kind, Token } from '@/lib/highlighter';

const joined = (tokens: Token[]) => tokens.map(({ text }) => text).join('');
const kindOf = (tokens: Token[], text: string): Kind | undefined =>
    tokens.find((token) => token.text.includes(text))?.kind;

/** What nanos mostly write: the name on the fence, some code, and a word in it with its colour. */
const CODE: [name: string, code: string, word: string, kind: Kind][] = [
    ['sh', '#!/bin/sh\nfor f in *.md; do echo "$f"; done # all', '# all', 'comment'],
    ['shell', 'if true; then ls; fi', 'then', 'keyword'],
    ['console', '$ echo "hi"\nhi', '"hi"', 'string'],
    ['json', '{ "name": "Pip", "age": 3 }', '"name"', 'attribute'],
    ['yaml', 'name: Pip\nage: 3 # years', '# years', 'comment'],
    ['toml', '[nano]\nname = "Pip"', '"Pip"', 'string'],
    ['py', 'def hello(name):\n    return f"Hi {name}"', 'hello', 'name'],
    ['js', 'const a = `Hi ${name}`;', 'const', 'keyword'],
    ['ts', 'interface Nano { age: number }', 'interface', 'keyword'],
    ['jsx', 'const a = <Nano name="Pip" />;', '"Pip"', 'string'],
    ['tsx', 'const a: ReactNode = <p title="Pip">Hi</p>;', '"Pip"', 'string'],
    ['tsx', 'const a = <a onClick={() => { return 1; }}>{b ? "c" : 2}</a>;', 'return', 'keyword'],
    ['tsx', 'const a = <a onClick={() => { return 1; }}>{b ? "c" : 2}</a>;', '"c"', 'string'],
    ['html', '<p class="a">Hi</p><script>let a = 1;</script>', 'let', 'keyword'],
    ['css', '.nano { color: red; }', 'color', 'attribute'],
    ['sql', "SELECT * FROM nanos WHERE name = 'Pip'", 'SELECT', 'keyword'],
    ['rust', 'fn main() { println!("Hi"); }', 'main', 'name'],
    ['php', '<?php\nfunction hello() { return 3; }', 'return', 'keyword'],
    ['go', 'func main() { return }', 'func', 'keyword'],
    ['md', '# Notes\n\n- oats', '# Notes', 'name'],
    ['diff', '- oats\n+ rice', '- oats', 'removed'],
    ['dockerfile', 'FROM debian\nRUN echo "hi"', 'FROM', 'keyword'],
];

describe('tokenize', () => {
    test.each(CODE)('colours %s and keeps every character', async (name, code, word, kind) => {
        expect(await prepare(name)).toBe(true);

        const tokens = tokenize(code, name);

        expect(joined(tokens)).toBe(code);
        expect(kindOf(tokens, word)).toBe(kind);
    });

    test('says where each piece starts', async () => {
        await prepare('js');

        const code = 'const a = "b"; // c';

        for (const { at, text } of tokenize(code, 'js')) {
            expect(code.slice(at, at + text.length)).toBe(text);
        }
    });

    test('leaves a language it does not know plain', async () => {
        expect(await prepare('mermaid')).toBe(false);
        expect(await prepare('constructor')).toBe(false);
        expect(tokenize('let a', 'mermaid')).toEqual([{ at: 0, text: 'let a' }]);
    });

    test('keeps characters that are easy to lose', async () => {
        await prepare('sh');

        const code = '\ufeffecho \u202e"👩‍🚀 \u0000\ud800"\r\n\t⟨U+200B⟩ <b>&amp;</b>\u2028\n\n';

        expect(joined(tokenize(code, 'sh'))).toBe(code);
    });

    test('never takes back a colour while more lines come in', async () => {
        await prepare('tsx');

        const code = CODE.filter(([name]) => name === 'tsx')
            .map(([, line]) => `${line}\n`)
            .join('');
        let before = '';

        for (let end = 1; end <= code.length; end++) {
            const [finished] = finishedLines(code.slice(0, end));
            const kinds = tokenize(finished, 'tsx')
                .map(({ text, kind }) => `${kind ?? '-'},`.repeat(text.length))
                .join('');

            expect(kinds.startsWith(before)).toBe(true);
            before = finished ? kinds : '';
        }
    });

    test('leaves the rest of very long code plain', async () => {
        await prepare('js');

        const code = 'const a = 1;\n'.repeat(5_000);
        const tokens = tokenize(code, 'js');
        const rest = tokens.at(-1);

        expect(joined(tokens)).toBe(code);
        expect(rest?.kind).toBeUndefined();
        expect(rest?.at).toBeLessThanOrEqual(20_000);
        expect(code.charAt((rest?.at ?? 0) - 1)).toBe('\n');
    });

    test('gives up early on code that is made to be slow', async () => {
        await prepare('css');

        const code = 'a\n'.repeat(10_000);
        let now = 0;
        // Every part takes a second...
        const clock = spyOn(performance, 'now').mockImplementation(() => (now += 1_000));

        try {
            const tokens = tokenize(code, 'css');

            expect(joined(tokens)).toBe(code);
            expect(clock).toHaveBeenCalledTimes(2);
            expect(tokens.at(-1)?.kind).toBeUndefined();
            expect(tokens.at(-1)?.text.length).toBeGreaterThan(code.length / 2);
        } finally {
            clock.mockRestore();
        }
    });

    test('makes no more pieces than a page can draw quickly', async () => {
        await prepare('json');

        const code = '[1,2,3,4,5,6,7,8,9,10,11,12,13,14,15],\n'.repeat(500);
        // On a busy machine it would give up before it gets there...
        const clock = spyOn(performance, 'now').mockReturnValue(0);

        try {
            const tokens = tokenize(code, 'json');

            expect(tokens).toHaveLength(MOST_PIECES + 1);
            expect(tokens.at(-1)?.kind).toBeUndefined();
            expect(joined(tokens)).toBe(code);
        } finally {
            clock.mockRestore();
        }
    });

    test('stops at a line that is too long to read quickly', async () => {
        await prepare('js');

        const code = `let a;\n${'a'.repeat(5_000)}\nlet b;`;

        expect(tokenize(code, 'js').at(-1)).toEqual({
            at: 7,
            text: code.slice(7),
            kind: undefined,
        });
        expect(joined(tokenize(code, 'js'))).toBe(code);
    });
});

test('languageOf goes by the name of a file', () => {
    expect(languageOf('notes/backup.sh')).toBe('sh');
    expect(languageOf('/workspace/App.TSX')).toBe('tsx');
    expect(languageOf('app/Dockerfile.dev')).toBe('dockerfile');
    expect(languageOf('Makefile')).toBe('makefile');
    expect(languageOf('.env')).toBe('env');
    expect(languageOf('')).toBe('');
});

test('finishedLines keeps the line that is being written apart', () => {
    expect(finishedLines('a\nb')).toEqual(['a\n', 'b']);
    expect(finishedLines('a\n')).toEqual(['a\n', '']);
    expect(finishedLines('a')).toEqual(['', 'a']);
});
