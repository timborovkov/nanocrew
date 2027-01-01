import { bareOf, findWords, wordsSpot } from '@/lib/comments';
import type { Spot } from '@/lib/comments';

/** The text in an element, and where each part of it is. */
export interface TextIn {
    bare: ReturnType<typeof bareOf>;
    parts: { node: Text; start: number }[];
}

/** All of it that can be selected, because only that can have a comment. */
export function textIn(element: Element): TextIn {
    const walker = document.createTreeWalker(element, NodeFilter.SHOW_TEXT);
    const parts: TextIn['parts'] = [];
    let text = '';

    while (walker.nextNode()) {
        const node = walker.currentNode as Text;

        if (!node.parentElement?.closest('.select-none')) {
            parts.push({ node, start: text.length });
            text += node.data;
        }
    }

    return { bare: bareOf(text), parts };
}

/** Where the words of a comment are on the page. Nothing, if they're gone. */
export function rangeOf({ bare, parts }: TextIn, spot: Spot): Range | undefined {
    const place = spot.kind === 'words' ? findWords(bare, spot) : undefined;
    const from = place && parts.findLast(({ start }) => start <= place.start);
    const to = place && parts.findLast(({ start }) => start < place.end);

    if (!from || !to) {
        return undefined;
    }

    const range = document.createRange();
    range.setStart(from.node, place.start - from.start);
    range.setEnd(to.node, place.end - to.start);

    return range;
}

/** What's selected in an element, with what's around it. */
export function selectedIn(element: Element): Spot | undefined {
    const selection = getSelection();

    if (!selection || selection.rangeCount === 0) {
        return undefined;
    }

    const range = selection.getRangeAt(0);
    const before = document.createRange();
    before.selectNodeContents(element);
    const after = before.cloneRange();

    if (!element.contains(range.startContainer)) {
        return undefined;
    }

    before.setEnd(range.startContainer, range.startOffset);

    // Three clicks on the last line also select the start of what comes after it...
    if (element.contains(range.endContainer)) {
        after.setStart(range.endContainer, range.endOffset);
    } else {
        after.collapse(false);
    }

    return wordsSpot(selection.toString(), before.toString(), after.toString());
}
