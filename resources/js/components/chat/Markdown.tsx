import { ImageIcon } from 'lucide-react';
import { Component, memo, useRef, useState } from 'react';
import type { ComponentProps, ReactNode } from 'react';
import ReactMarkdown from 'react-markdown';
import remarkBreaks from 'remark-breaks';
import remarkGfm from 'remark-gfm';

import CopyButton from '@/components/chat/CopyButton';
import { Button } from '@/components/ui/button';
import { splitIntoBubbles } from '@/lib/bubbles';
import { imageHost, isTooMuch, refuseHuge, safeUrl, settleStreaming } from '@/lib/markdown';

interface Props {
    text: string;
    /** Whether more of it is still on its way. */
    streaming?: boolean;
    /** Show each paragraph in a bubble of its own, for use in a `Message`. */
    inBubbles?: boolean;
}

const REMARK = [remarkGfm, remarkBreaks, refuseHuge];
const REHYPE = [splitIntoBubbles];

/**
 * What a nano wrote, which nobody checked. HTML stays text, and a link only works if its address is
 * safe. An image from another site waits for a click, because asking for it can already tell that
 * site what the nano was tricked into putting in the address. What can't be drawn is shown as written.
 */
export default memo(function Markdown({ text, streaming = false, inBubbles = false }: Props) {
    const asWritten = (
        <p dir="auto" className={`wrap-anywhere whitespace-pre-wrap ${inBubbles ? 'bubble' : ''}`}>
            {text}
        </p>
    );

    if (isTooMuch(text)) {
        return asWritten;
    }

    const drawn = (
        <ReactMarkdown
            remarkPlugins={REMARK}
            rehypePlugins={inBubbles ? REHYPE : undefined}
            urlTransform={safeUrl}
            components={PARTS}
        >
            {streaming ? settleStreaming(text) : text}
        </ReactMarkdown>
    );

    return (
        <Attempt text={text} otherwise={asWritten}>
            {inBubbles ? (
                drawn
            ) : (
                <div dir="auto" className="markdown">
                    {drawn}
                </div>
            )}
        </Attempt>
    );
});

interface AttemptProps {
    text: string;
    otherwise: ReactNode;
    children: ReactNode;
}

/** Falls back when text can't be drawn. Deep nesting can run the parser out of stack. */
class Attempt extends Component<AttemptProps, { failedOn?: string }> {
    override state: { failedOn?: string } = {};

    static getDerivedStateFromError() {
        return { failedOn: '' };
    }

    override componentDidCatch() {
        this.setState({ failedOn: this.props.text });
    }

    override render() {
        const { text, otherwise, children } = this.props;
        const { failedOn } = this.state;

        // Text that changed since, because more of it arrived, gets another try...
        return failedOn === '' || failedOn === text ? otherwise : children;
    }
}

const PARTS = { a: SafeLink, img: ImageOnRequest, pre: Code };

function SafeLink({ href, title, children }: ComponentProps<'a'>) {
    if (!href) {
        return <span>{children}</span>;
    }

    return (
        <a href={href} title={title ?? href} target="_blank" rel="noreferrer noopener">
            {children}
        </a>
    );
}

function ImageOnRequest({ src, alt = '' }: ComponentProps<'img'>) {
    // The address they said yes to, because it may still change...
    const [allowed, setAllowed] = useState('');
    const address = typeof src === 'string' ? src : '';
    const host = imageHost(address);

    if (!host) {
        return alt;
    }

    if (allowed === address) {
        return <img src={address} alt={alt} loading="lazy" referrerPolicy="no-referrer" />;
    }

    return (
        <Button
            variant="outline"
            size="sm"
            className="max-w-full align-middle"
            onClick={(event) => {
                // An image can be inside a link...
                event.preventDefault();
                setAllowed(address);
            }}
        >
            <ImageIcon />
            <span className="truncate">{alt ? `Show image: ${alt}` : 'Show image'}</span>
            <span className="truncate text-muted-foreground">{host}</span>
        </Button>
    );
}

function Code({ children }: ComponentProps<'pre'>) {
    const code = useRef<HTMLPreElement>(null);

    return (
        <div className="group/code relative">
            <pre ref={code} className="pointer-coarse:pt-10">
                {children}
            </pre>
            <CopyButton
                label="Copy code"
                read={() => code.current?.textContent.replace(/\n$/, '') ?? ''}
                className="absolute top-1 right-1 rounded-md bg-background pointer-coarse:top-0 pointer-coarse:right-0 pointer-fine:opacity-0 pointer-fine:group-hover/code:opacity-100"
            />
        </div>
    );
}
