import CodeText from '@/components/CodeText';

interface Props {
    source: string;
    language: string | null;
    /** Whether long lines go on below, as text does, and not to the side, as code does. */
    wraps: boolean;
}

/** The text that something is made of. Only code has numbered lines, because people talk about those. */
export default function SourceText({ source, language, wraps }: Props) {
    const code = <CodeText language={language ?? undefined}>{source}</CodeText>;

    if (wraps) {
        return (
            <pre className="p-5 font-mono text-body-sm leading-5 wrap-anywhere whitespace-pre-wrap md:px-8">
                {code}
            </pre>
        );
    }

    const lines = source.replace(/\n$/, '').split('\n').length;

    return (
        <div className="flex w-max min-w-full py-4 font-mono text-body-sm leading-5 print:w-auto">
            <pre
                aria-hidden="true"
                className="sticky left-0 bg-background pr-4 pl-5 text-right text-faint-foreground select-none"
            >
                {Array.from({ length: lines }, (_, index) => index + 1).join('\n')}
            </pre>
            <pre className="pr-8 print:whitespace-pre-wrap">{code}</pre>
        </div>
    );
}
