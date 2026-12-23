import { refractor } from 'refractor/core';
import type { Syntax } from 'refractor/core';
import css from 'refractor/css';
import javascript from 'refractor/javascript';
import markup from 'refractor/markup';

// Everything here arrives on its own, the first time there's code to show. Import only its types.

export type Kind =
    'comment' | 'keyword' | 'string' | 'number' | 'name' | 'type' | 'attribute' | 'removed';

/** A piece of code in one colour. */
export interface Token {
    /** Where it starts. */
    at: number;
    text: string;
    /** Missing if it needs no colour. */
    kind?: Kind;
}

type Load = () => Promise<{ default: Syntax }>;

/** Each grammar, with the other names and file endings it goes by. */
const GRAMMARS: Record<string, [load: Load, names?: string]> = {
    apacheconf: [() => import('refractor/apacheconf'), 'apache htaccess'],
    bash: [() => import('refractor/bash'), 'sh shell zsh ksh bashrc profile env'],
    batch: [() => import('refractor/batch'), 'bat cmd dos'],
    c: [() => import('refractor/c'), 'h'],
    clojure: [() => import('refractor/clojure'), 'clj cljs'],
    cmake: [() => import('refractor/cmake')],
    cpp: [() => import('refractor/cpp'), 'c++ cc cxx hpp hh ino'],
    csharp: [() => import('refractor/csharp'), 'cs c#'],
    css: [() => Promise.resolve({ default: css })],
    dart: [() => import('refractor/dart')],
    diff: [() => import('refractor/diff'), 'patch'],
    django: [() => import('refractor/django'), 'jinja jinja2 j2'],
    docker: [() => import('refractor/docker'), 'dockerfile containerfile'],
    elixir: [() => import('refractor/elixir'), 'ex exs'],
    erlang: [() => import('refractor/erlang'), 'erl'],
    go: [() => import('refractor/go'), 'golang'],
    graphql: [() => import('refractor/graphql'), 'gql'],
    groovy: [() => import('refractor/groovy'), 'gradle'],
    haskell: [() => import('refractor/haskell'), 'hs'],
    hcl: [() => import('refractor/hcl'), 'tf terraform'],
    http: [() => import('refractor/http')],
    ini: [() => import('refractor/ini'), 'cfg conf editorconfig gitconfig service'],
    java: [() => import('refractor/java')],
    json: [() => import('refractor/json'), 'jsonc json5 jsonl ndjson webmanifest'],
    jsx: [() => import('refractor/jsx'), 'js javascript mjs cjs'],
    julia: [() => import('refractor/julia'), 'jl'],
    kotlin: [() => import('refractor/kotlin'), 'kt kts'],
    latex: [() => import('refractor/latex'), 'tex'],
    less: [() => import('refractor/less')],
    lua: [() => import('refractor/lua')],
    makefile: [() => import('refractor/makefile'), 'make mk'],
    markdown: [() => import('refractor/markdown'), 'md mdx mkd'],
    markup: [
        () => Promise.resolve({ default: markup }),
        'html htm xhtml xml svg rss atom plist vue svelte',
    ],
    nginx: [() => import('refractor/nginx'), 'nginxconf'],
    nix: [() => import('refractor/nix')],
    objectivec: [() => import('refractor/objectivec'), 'objc m mm'],
    perl: [() => import('refractor/perl'), 'pl pm'],
    php: [() => import('refractor/php')],
    powershell: [() => import('refractor/powershell'), 'ps1 pwsh ps'],
    properties: [() => import('refractor/properties')],
    protobuf: [() => import('refractor/protobuf'), 'proto'],
    python: [() => import('refractor/python'), 'py py3 python3 pyi'],
    r: [() => import('refractor/r')],
    ruby: [() => import('refractor/ruby'), 'rb gemfile rakefile gemspec'],
    rust: [() => import('refractor/rust'), 'rs'],
    sass: [() => import('refractor/sass')],
    scala: [() => import('refractor/scala')],
    scss: [() => import('refractor/scss')],
    'shell-session': [() => import('refractor/shell-session'), 'console shellsession'],
    sql: [() => import('refractor/sql'), 'sqlite mysql postgres postgresql psql pgsql'],
    swift: [() => import('refractor/swift')],
    toml: [() => import('refractor/toml'), 'lock'],
    tsx: [() => import('refractor/tsx')],
    typescript: [() => import('refractor/typescript'), 'ts mts cts'],
    vim: [() => import('refractor/vim')],
    yaml: [() => import('refractor/yaml'), 'yml'],
    zig: [() => import('refractor/zig')],
};

const NAMES = new Map(
    Object.entries(GRAMMARS).flatMap(([grammar, [, names = '']]) =>
        [grammar, ...names.split(' ')].filter(Boolean).map((name) => [name, grammar] as const),
    ),
);

/** What a grammar calls a piece, and its colour. In the names left out, the colour stays as it was. */
const KINDS: Record<string, Kind | null> = {
    comment: 'comment',
    prolog: 'comment',
    doctype: 'comment',
    keyword: 'keyword',
    boolean: 'keyword',
    null: 'keyword',
    tag: 'keyword',
    rule: 'keyword',
    delimiter: 'keyword',
    string: 'string',
    'template-string': 'string',
    'triple-quoted-string': 'string',
    char: 'string',
    regex: 'string',
    url: 'string',
    'attr-value': 'string',
    'code-snippet': 'string',
    inserted: 'string',
    number: 'number',
    constant: 'number',
    entity: 'number',
    function: 'name',
    title: 'name',
    selector: 'name',
    builtin: 'type',
    'class-name': 'type',
    decorator: 'type',
    macro: 'type',
    key: 'attribute',
    property: 'attribute',
    variable: 'attribute',
    'attr-name': 'attribute',
    deleted: 'removed',
    // Code inside something else, such as `${name}` in a string, is code again...
    interpolation: null,
    script: null,
    content: null,
    'plain-text': null,
};

/** Code past this many characters stays plain, and so does the rest from a very long line on. */
const MOST = 20_000;
const LONGEST_LINE = 500;

/** After this many pieces the rest stays plain too, because each is an element on the page. */
export const MOST_PIECES = 3_000;

// Some grammars take quadratic time for code made to be slow, which would freeze the page. So long
// code is tried in part first, and gets no further than the part that took this many milliseconds.
const FIRST_PART = 1_000;
const TOO_LONG = 50;

interface Reading {
    grammar: string;
    /** As far as it got. */
    code: string;
    tokens: Token[];
    /** Whether going further would take too long. */
    slow: boolean;
}

/** The last thing that was read. More of the same code, while it's being written, goes on from there. */
let latest: Reading | undefined;

// HTML knows the scripts and styles inside it only if they come after it...
[markup, css, javascript].forEach((grammar) => refractor.register(grammar));

/** Get the grammar for a name ready. Says whether there is one. */
export async function prepare(name: string): Promise<boolean> {
    const grammar = NAMES.get(name);
    const load = grammar && GRAMMARS[grammar]?.[0];

    if (!load) {
        return false;
    }

    // It brings the ones it can have inside it...
    refractor.register((await load()).default);

    return true;
}

/** Split code into coloured pieces, which together are exactly the code. The grammar must be ready. */
export function tokenize(code: string, name: string): Token[] {
    const grammar = NAMES.get(name);
    const most = endOfColor(code, MOST);

    if (!grammar || most === 0) {
        return [{ at: 0, text: code }];
    }

    const { code: done, tokens } = readUpTo(code, most, grammar);

    const pieces = tokens.slice(0, MOST_PIECES);
    const end = tokens[MOST_PIECES]?.at ?? done.length;

    return end < code.length ? [...pieces, { at: end, text: code.slice(end) }] : pieces;
}

function readUpTo(code: string, most: number, grammar: string): Reading {
    const isMore = latest?.grammar === grammar && code.startsWith(latest.code);
    let reading: Reading =
        isMore && latest ? latest : { grammar, code: '', tokens: [], slow: false };

    while (reading.code.length < most && !reading.slow) {
        const size = Math.max(FIRST_PART, reading.code.length * 2);
        const part = code.slice(0, endOfColor(code, Math.min(size, most)));
        const started = performance.now();
        const tokens = read(part, grammar);

        reading = {
            grammar,
            code: part,
            tokens,
            slow: performance.now() - started > TOO_LONG,
        };
    }

    latest = reading;

    return reading;
}

/** Where colour has to end. Never inside a line, so the end stays put while more is written. */
function endOfColor(code: string, most: number): number {
    let start = 0;

    while (start < code.length) {
        const newline = code.indexOf('\n', start);
        const end = newline === -1 ? code.length : newline + 1;

        if (end > most || end - start > LONGEST_LINE) {
            break;
        }

        start = end;
    }

    return start;
}

function read(code: string, grammar: string): Token[] {
    const tokens: Token[] = [];

    try {
        collect(refractor.highlight(code, grammar).children, undefined, tokens);
    } catch {
        return [{ at: 0, text: code }];
    }

    // Whatever a grammar does, the code itself has to stay as it was...
    return tokens.map(({ text }) => text).join('') === code ? tokens : [{ at: 0, text: code }];
}

interface Part {
    type: string;
    value?: string;
    properties?: { className?: unknown };
    children?: Part[];
}

function collect(parts: Part[], kind: Kind | undefined, tokens: Token[]): void {
    for (const part of parts) {
        if (part.children) {
            collect(part.children, kindOf(part, kind), tokens);
            continue;
        }

        const text = part.value ?? '';
        const last = tokens.at(-1);

        if (last && last.kind === kind) {
            last.text += text;
        } else {
            tokens.push({ at: last ? last.at + last.text.length : 0, text, kind });
        }
    }
}

function kindOf({ properties }: Part, around: Kind | undefined): Kind | undefined {
    const names = Array.isArray(properties?.className) ? properties.className.map(String) : [];
    const name = names.find((each) => Object.hasOwn(KINDS, each));

    return name ? (KINDS[name] ?? undefined) : around;
}
