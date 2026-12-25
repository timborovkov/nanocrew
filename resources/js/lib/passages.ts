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
                properties: { className: ['passage', 'markdown'], dir: 'auto' },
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
