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
 * A rehype plugin that shows a long message as several short ones, a bubble for each paragraph. A
 * heading stays with what's under it, and a list, code or a table with the words that lead up to it.
 * It works on the parsed message, so it can't cut through any of them.
 */
export function splitIntoBubbles() {
    return (tree: Part): void => {
        const bubbles: Part[][] = [];
        let previous: Part | undefined;

        for (const part of tree.children ?? []) {
            if (part.type === 'text' && !part.value?.trim()) {
                continue;
            }

            // The gap between two bubbles already is a line between them...
            if (part.tagName === 'hr') {
                previous = undefined;
                continue;
            }

            if (startsBubble(part, previous)) {
                bubbles.push([part]);
            } else {
                bubbles.at(-1)?.push(part);
            }

            previous = part;
        }

        if (bubbles.length > 0) {
            tree.children = bubbles.map((children) => ({
                type: 'element',
                tagName: 'div',
                properties: { className: ['bubble', 'markdown'], dir: 'auto' },
                children,
            }));
        }
    };
}

function startsBubble({ tagName = '' }: Part, previous: Part | undefined): boolean {
    if (!previous) {
        return true;
    }

    return (tagName === 'p' || HEADING.test(tagName)) && !HEADING.test(previous.tagName ?? '');
}
