// Adapted from Rakazo (https://github.com/elie222/rakazo), Apache-2.0. Changed for Nanocrew.
import { ImageIcon } from 'lucide-react';
import { Component, memo, useRef, useState } from 'react';
import type { ComponentProps, ReactNode } from 'react';
import ReactMarkdown from 'react-markdown';
import type { Components, ExtraProps } from 'react-markdown';
import remarkBreaks from 'remark-breaks';
import remarkGfm from 'remark-gfm';

import CopyButton from '@/components/chat/CopyButton';
import { Button } from '@/components/ui/button';
import { imageHost, isTooMuch, refuseHuge, safeUrl, settleStreaming } from '@/lib/markdown';

interface Props {
    text: string;
    streaming?: boolean;
}

const PLUGINS = [remarkGfm, remarkBreaks, refuseHuge];

/**
 * What a nano wrote. None of it is trusted: HTML in it is shown as text, a link needs a safe
 * address, and an image on another site isn't fetched until it's asked for, because its address
 * can carry something the nano was tricked into sending.
 *
 * Text that's too much to draw is shown as it was written.
 */
export default memo(function Markdown({ text, streaming = false }: Props) {
    if (isTooMuch(text)) {
        return <PlainText text={text} />;
    }

    return (
        <PlainTextOnFailure text={text}>
            <div className="markdown" dir="auto">
                <ReactMarkdown
                    remarkPlugins={PLUGINS}
                    urlTransform={safeUrl}
                    components={COMPONENTS}
                >
                    {streaming ? settleStreaming(text) : text}
                </ReactMarkdown>
            </div>
        </PlainTextOnFailure>
    );
});

function PlainText({ text }: { text: string }) {
    return (
        <p dir="auto" className="wrap-anywhere whitespace-pre-wrap">
            {text}
        </p>
    );
}

interface Failure {
    text: string;
    failed: boolean;
}

/** The parser calls itself for each level, so deep nesting can run it out of stack. */
class PlainTextOnFailure extends Component<{ text: string; children: ReactNode }, Failure> {
    override state = { text: this.props.text, failed: false };

    static getDerivedStateFromProps({ text }: { text: string }, state: Failure): Failure | null {
        return text === state.text ? null : { text, failed: false };
    }

    static getDerivedStateFromError(): Partial<Failure> {
        return { failed: true };
    }

    override render() {
        return this.state.failed ? <PlainText text={this.props.text} /> : this.props.children;
    }
}

const COMPONENTS: Components = { a: Anchor, img: RemoteImage, pre: CodeBlock };

function Anchor({ href, title, children }: ComponentProps<'a'> & ExtraProps) {
    return href ? (
        <a href={href} title={title ?? href} target="_blank" rel="noreferrer noopener">
            {children}
        </a>
    ) : (
        <span>{children}</span>
    );
}

function RemoteImage({ src, alt = '' }: ComponentProps<'img'> & ExtraProps) {
    // Remembers which one was asked for, so a changed address has to ask again...
    const [shown, setShown] = useState<string>();
    const host = typeof src === 'string' ? imageHost(src) : undefined;

    if (!host || typeof src !== 'string') {
        return alt;
    }

    if (shown === src) {
        return <img src={src} alt={alt} loading="lazy" referrerPolicy="no-referrer" />;
    }

    return (
        <Button
            variant="outline"
            size="sm"
            className="max-w-full align-middle"
            onClick={(event) => {
                // It may be inside a link...
                event.preventDefault();
                setShown(src);
            }}
        >
            <ImageIcon />
            <span className="truncate">Show image{alt && `: ${alt}`}</span>
            <span className="truncate text-muted-foreground">{host}</span>
        </Button>
    );
}

function CodeBlock({ children }: ComponentProps<'pre'> & ExtraProps) {
    const block = useRef<HTMLPreElement>(null);

    return (
        <div className="group/code relative my-2.5">
            <pre ref={block}>{children}</pre>
            <CopyButton
                label="Copy code"
                read={() => (block.current?.textContent ?? '').replace(/\n$/, '')}
                className="absolute top-1.5 right-1.5 rounded-lg bg-muted pointer-fine:opacity-0 pointer-fine:group-hover/code:opacity-100"
            />
        </div>
    );
}
