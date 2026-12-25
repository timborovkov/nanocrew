/** Deeper than this on one line, a list or quote takes the parser seconds, and has no room to be read. */
const MAX_ON_A_LINE = 10;
/** How deep all lines are together. Every line asks again whether it goes on with all it's in. */
const MAX_IN_ALL = 10_000;
/** How many links, pictures or marks for bold can be inside each other. */
const MAX_INSIDE = 50;

/** What begins a quote, an item of a list or a footnote, each of which can hold the next. */
const BEGINNING = /[ \t]*(?:>|(?:[-+*]|\d{1,9}[.)]|\[\^[^\]\s]+\]:)(?=[ \t]|$))/y;
const DIVIDER = /^[ \t]*([-*])(?:[ \t]*\1)*[ \t]*$/;

/** Whether Markdown has so much inside each other that reading it would freeze the page. */
export function isTooDeep(markdown: string): boolean {
    return areLinesTooDeep(markdown) || areBracketsTooDeep(markdown) || areMarksTooDeep(markdown);
}

function areLinesTooDeep(markdown: string): boolean {
    let depth = 0;
    let total = 0;
    let isAfterGap = true;

    for (const line of markdown.split(/\r\n|[\r\n]/)) {
        const indent = line.search(/[^ \t]/);
        const begun = indent === -1 || DIVIDER.test(line) ? 0 : beginningsOf(line);

        if (begun > MAX_ON_A_LINE) {
            return true;
        }

        if (begun > 0) {
            depth = begun + Math.floor(indent / 2);
        } else if (isAfterGap && indent === 0) {
            depth = 0;
        }

        isAfterGap = indent === -1;
        total += depth;
    }

    return total > MAX_IN_ALL;
}

function beginningsOf(line: string): number {
    let count = 0;

    BEGINNING.lastIndex = 0;

    while (BEGINNING.test(line)) {
        count += 1;
    }

    return count;
}

function areBracketsTooDeep(markdown: string): boolean {
    const pairs = new Pairs();

    for (const [bracket] of markdown.matchAll(/[[\]]/g)) {
        if (bracket === '[') {
            pairs.open();
        } else {
            pairs.close();
        }
    }

    return pairs.deepest > MAX_INSIDE;
}

function areMarksTooDeep(markdown: string): boolean {
    const pairs = new Pairs();

    for (const { 0: marks, index } of markdown.matchAll(/\*+|_+|~+/g)) {
        const isBeforeWord = /\S/.test(markdown[index + marks.length] ?? ' ');
        const isAfterWord = /\S/.test(markdown[index - 1] ?? ' ');
        // Between two letters it ends what's open...
        const isEnd = isAfterWord && (!isBeforeWord || pairs.hasOpen);

        for (let mark = 0; mark < marks.length && (isEnd || isBeforeWord); mark += 1) {
            if (isEnd) {
                pairs.close();
            } else {
                pairs.open();
            }
        }
    }

    return pairs.deepest > MAX_INSIDE;
}

/** Counts how many pairs are inside each other. What's never closed costs next to nothing. */
class Pairs {
    deepest = 0;
    /** For each one that's open, how deep it is inside. */
    private readonly inside: number[] = [];

    get hasOpen(): boolean {
        return this.inside.length > 0;
    }

    open(): void {
        this.inside.push(0);
    }

    close(): void {
        const depth = this.inside.pop();

        if (depth === undefined) {
            return;
        }

        this.deepest = Math.max(this.deepest, depth + 1);

        const around = this.inside.length - 1;

        if (around >= 0) {
            this.inside[around] = Math.max(this.inside[around] ?? 0, depth + 1);
        }
    }
}
