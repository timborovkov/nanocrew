import { memo, useRef } from 'react';

import { finishedLines, useHighlight } from '@/lib/highlight';
import type { Kind, Token } from '@/lib/highlighter';

const COLORS: Record<Kind, string> = {
    comment: 'text-code-comment',
    keyword: 'text-code-keyword',
    string: 'text-code-string',
    number: 'text-code-number',
    name: 'text-code-name',
    type: 'text-code-type',
    attribute: 'text-code-attribute',
    removed: 'text-code-removed',
};

interface Props {
    children: string;
    /** A language's name or a file ending. Without one it stays plain. */
    language?: string;
    /** Whether more of it is still on its way. */
    writing?: boolean;
}

/** Code in colour. Its characters are always exactly the ones it was given. */
export default function CodeText({ children, language = '', writing = false }: Props) {
    const [finished, rest] = writing ? finishedLines(children) : [children, ''];

    return (
        <>
            <Colored code={finished} language={language} />
            {rest}
        </>
    );
}

/** On its own, so that a growing last line doesn't draw all the others again. */
const Colored = memo(function Colored({ code, language }: { code: string; language: string }) {
    const place = useRef<HTMLSpanElement>(null);
    const read = useHighlight(code, language, place);

    return (
        <span ref={place}>
            {read && <Pieces tokens={read.tokens} />}
            {code.slice(read?.code.length ?? 0)}
        </span>
    );
});

/**
 * Always in one element of their own. React puts thousands of new pieces into an element that's
 * already on the page one by one, looking past all the others each time, and that takes seconds.
 */
export function Pieces({ tokens }: { tokens: Token[] }) {
    return (
        <span>
            {tokens.map(({ at, text, kind }) =>
                kind ? (
                    <span key={at} className={COLORS[kind]}>
                        {text}
                    </span>
                ) : (
                    text
                ),
            )}
        </span>
    );
}
