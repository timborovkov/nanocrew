import { moreLines, nameOfLines } from '@/lib/pull-comments';
import { reveal } from '@/lib/reveal';
import type { CommentedLines } from '@/lib/types';

/** More than this is folded, because the comment is what matters. */
const MOST = 6;

/** The lines of a pull request that a part of a message is about. A stranger may have written them. */
export default function QuotedLines({ lines }: { lines: CommentedLines }) {
    const { path, repository, number, code, is_cut: isCut } = lines;
    const all = code.split('\n');
    const first = all.slice(0, MOST).join('\n');
    const rest = all.slice(MOST).join('\n');

    return (
        <div className="chat-quote">
            <p title={`${reveal(repository)} #${number}`}>
                <span className="sr-only">About </span>
                <span className="font-mono text-label">{reveal(path)}</span>, {nameOfLines(lines)}
            </p>
            {code && (
                <pre className="mt-0.5 font-mono text-label wrap-anywhere whitespace-pre-wrap">
                    {reveal(first)}
                </pre>
            )}
            {(rest || isCut) && (
                <details className="font-mono text-label">
                    <summary className="w-fit cursor-pointer rounded-sm font-sans outline-none focus-visible:ring-2 focus-visible:ring-ring pointer-coarse:py-2.5">
                        {rest ? moreLines(all.length - MOST) : 'Cut short'}
                    </summary>
                    <pre className="font-mono wrap-anywhere whitespace-pre-wrap">
                        {reveal(rest)}
                    </pre>
                    {isCut && <p className="font-sans">The rest wasn’t sent.</p>}
                </details>
            )}
        </div>
    );
}
