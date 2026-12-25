import ReactMarkdown from 'react-markdown';
import remarkBreaks from 'remark-breaks';
import remarkGfm from 'remark-gfm';

import Attempt from '@/components/Attempt';
import SiteOf from '@/components/SiteOf';
import { isTooMuch, refuseHuge, safeUrl } from '@/lib/markdown';
import { reveal } from '@/lib/reveal';

const PLUGINS = [remarkGfm, remarkBreaks, refuseHuge];

/**
 * Text on a page, which a nano wrote and a stranger may read. HTML stays text, and a link needs a safe
 * address. A picture in it is never loaded, only its words are shown, because asking another site for
 * one tells that site who's reading. What can't be drawn is shown as it was written.
 */
export default function PageText({ text }: { text: string }) {
    const asWritten = <p className="wrap-anywhere whitespace-pre-wrap">{text}</p>;

    return (
        <div className="page-text" dir="auto">
            {isTooMuch(text) ? (
                asWritten
            ) : (
                <Attempt of={text} otherwise={asWritten}>
                    <div className="markdown">
                        <ReactMarkdown
                            remarkPlugins={PLUGINS}
                            urlTransform={safeUrl}
                            components={{
                                // The page's title is the only heading of the first level...
                                h1: 'h2',
                                img: ({ alt }) => alt,
                                a: ({ href, children, node }) =>
                                    href ? (
                                        <>
                                            <a
                                                href={href}
                                                title={reveal(shownAddress(href))}
                                                target="_blank"
                                                rel="noreferrer noopener nofollow"
                                            >
                                                {children}
                                            </a>
                                            <SiteOf href={href} link={node} />
                                        </>
                                    ) : (
                                        <span>{children}</span>
                                    ),
                            }}
                        >
                            {text}
                        </ReactMarkdown>
                    </div>
                </Attempt>
            )}
        </div>
    );
}

/** An address as it reads. The parser spells hidden characters out as codes, which say little. */
function shownAddress(href: string): string {
    try {
        return decodeURI(href);
    } catch {
        return href;
    }
}
