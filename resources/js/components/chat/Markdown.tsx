import { ImageIcon } from 'lucide-react';
import { Component, createContext, memo, use, useState } from 'react';
import type { ComponentProps, ReactNode } from 'react';
import ReactMarkdown from 'react-markdown';
import type { ExtraProps } from 'react-markdown';
import remarkBreaks from 'remark-breaks';
import remarkGfm from 'remark-gfm';

import CopyButton from '@/components/chat/CopyButton';
import CodeText from '@/components/CodeText';
import { Button } from '@/components/ui/button';
import { splitIntoBubbles } from '@/lib/bubbles';
import { codeIn, imageHost, isTooMuch, refuseHuge, safeUrl, settleStreaming } from '@/lib/markdown';

interface Props {
    text: string;
    /** Whether more of it is still on its way. */
    streaming?: boolean;
    /** Show each paragraph in a bubble of its own, for use in a `Message`. */
    inBubbles?: boolean;
}

const REMARK = [remarkGfm, remarkBreaks, refuseHuge];
const REHYPE = [splitIntoBubbles];

/** Where the text ends for now, if it's still being written. */
const EndSoFar = createContext(Infinity);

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

    // Everything that reads the text happens inside the attempt, so it can't take the page along...
    return (
        <Attempt text={text} otherwise={asWritten}>
            {inBubbles ? (
                <Drawn text={text} streaming={streaming} rehypePlugins={REHYPE} />
            ) : (
                <div dir="auto" className="markdown">
                    <Drawn text={text} streaming={streaming} />
                </div>
            )}
        </Attempt>
    );
});

interface DrawnProps {
    text: string;
    streaming: boolean;
    rehypePlugins?: typeof REHYPE;
}

function Drawn({ text, streaming, rehypePlugins }: DrawnProps) {
    const settled = streaming ? settleStreaming(text) : text;

    return (
        <EndSoFar value={streaming ? settled.length : Infinity}>
            <ReactMarkdown
                remarkPlugins={REMARK}
                rehypePlugins={rehypePlugins}
                urlTransform={safeUrl}
                components={PARTS}
            >
                {settled}
            </ReactMarkdown>
        </EndSoFar>
    );
}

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

function Code({ node }: ExtraProps) {
    const { text, language } = codeIn(node);
    const writing = (node?.position?.end.offset ?? 0) >= use(EndSoFar);

    return (
        <div className="group/code relative">
            <pre className="pointer-coarse:pt-10">
                <code>
                    <CodeText language={language} writing={writing}>
                        {text}
                    </CodeText>
                </code>
            </pre>
            <div className="absolute top-0.5 right-0.5 flex items-center rounded-md bg-background transition-opacity focus-within:opacity-100 pointer-coarse:top-0 pointer-coarse:right-0 pointer-fine:opacity-0 pointer-fine:group-hover/code:opacity-100">
                {text && language && (
                    <span className="max-w-32 truncate ps-2 text-label text-muted-foreground">
                        {language}
                    </span>
                )}
                <CopyButton label="Copy code" read={() => text} />
            </div>
        </div>
    );
}
