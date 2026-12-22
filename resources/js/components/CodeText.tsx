import { memo } from 'react';

import { finishedLines, useHighlight } from '@/lib/highlight';
import type { Kind } from '@/lib/highlighter';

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
    const tokens = useHighlight(code, language);

    if (!tokens) {
        return code;
    }

    return tokens.map(({ at, text, kind }) =>
        kind ? (
            <span key={at} className={COLORS[kind]}>
                {text}
            </span>
        ) : (
            text
        ),
    );
});
