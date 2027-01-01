/** A piece of a message on its way to HTML, as rehype hands it to a plugin. */
interface Part {
    type: string;
    tagName?: string;
    value?: string;
    properties?: Record<string, unknown>;
    children?: Part[];
}

const HEADING = /^h[1-6]$/;

/**
 * A rehype plugin that cuts what a nano wrote into passages, one for each paragraph, so each can move
 * into its place as it's written. A heading stays with what's under it, and a list, code or a table with
 * the words that lead up to it. It works on the parsed message, so it can't cut through any of them.
 */
export function splitIntoPassages() {
    return (tree: Part): void => {
        const passages: Part[][] = [];
        let previous: Part | undefined;

        for (const part of tree.children ?? []) {
            if (part.type === 'text' && !part.value?.trim()) {
                continue;
            }

            // The gap between two passages already is a line between them...
            if (part.tagName === 'hr') {
                previous = undefined;
                continue;
            }

            if (startsPassage(part, previous)) {
                passages.push([part]);
            } else {
                passages.at(-1)?.push(part);
            }

            previous = part;
        }

        if (passages.length > 0) {
            tree.children = passages.map((children) => ({
                type: 'element',
                tagName: 'div',
                properties: {
                    className: HEADING.test(children[0]?.tagName ?? '')
                        ? ['passage', 'with-heading', 'markdown']
                        : ['passage', 'markdown'],
                    dir: 'auto',
                },
                children,
            }));
        }
    };
}

function startsPassage({ tagName = '' }: Part, previous: Part | undefined): boolean {
    if (!previous) {
        return true;
    }

    return (tagName === 'p' || HEADING.test(tagName)) && !HEADING.test(previous.tagName ?? '');
}

/** Some of a message, and where in it that begins. */
interface Piece {
    start: number;
    text: string;
}

/** A new paragraph or heading, which ends any list or quote before it. */
const STARTS_ANEW = /^(?:\p{L}|\*\*[\p{L}\p{N}]|#{1,6} )/u;
/** A heading stays with what follows, and a line between two passages is dropped only where both are there. */
const GOES_ON = /^ {0,3}(?:#{1,6}(?:\s|$)|=+\s*$|(?:[-*_][ \t]*)+$)/;
const FENCE = /^(`{3,}|~{3,})([^`]*)$/;
/** HTML can go on after an empty line, and tables share one limit on how much is drawn (`refuseHuge`). */
const MAY_GO_ON = /^ {0,3}(?:<|:-|-+:)|```|~~~|-:?[ \t]*\||\|[ \t]*:?-/;

/**
 * The same passages as source, in pieces that are each read by themselves. What's in one but the last never
 * changes as more is written, so a long reply isn't read again from the start with every few words.
 */
export function piecesOf(markdown: string): Piece[] {
    // The address of a link or the text of a footnote may be needed anywhere, and few still end a line with
    // only a return...
    if (/\]:|\r(?!\n)/.test(markdown)) {
        return [{ start: 0, text: markdown }];
    }

    const pieces: Piece[] = [];
    let start = 0;
    let at = 0;
    let fence = '';
    let previous = '';
    let previousStart = 0;
    let isAfterGap = false;

    for (const line of markdown.split('\n')) {
        const [, marks = '', rest = ''] = line.match(FENCE) ?? [];

        if (fence) {
            if (marks.startsWith(fence) && rest.trim() === '') {
                fence = '';
            } else if (MAY_GO_ON.test(line)) {
                break;
            }
        } else if (marks) {
            fence = marks;
        } else if (MAY_GO_ON.test(line)) {
            // That was the heading of a table, which stays with the words before it...
            if (previousStart === start) {
                start = pieces.pop()?.start ?? start;
            }

            break;
        } else if (isAfterGap && previous && !GOES_ON.test(previous) && STARTS_ANEW.test(line)) {
            pieces.push({ start, text: markdown.slice(start, at) });
            start = at;
        }

        isAfterGap = /^[ \t\r]*$/.test(line);
        previous = isAfterGap ? previous : line;
        previousStart = at;
        at += line.length + 1;
    }

    return [...pieces, { start, text: markdown.slice(start) }];
}
