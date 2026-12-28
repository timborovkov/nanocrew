import type { ReactNode } from 'react';

/** What to do at a company, step by step. */
export function Steps({ children }: { children: ReactNode }) {
    return (
        <ol className="list-decimal space-y-3 pl-5 text-body marker:text-muted-foreground [&>li>div]:mt-2">
            {children}
        </ol>
    );
}

export function Fact({ children }: { children: ReactNode }) {
    return <p className="text-body-sm text-muted-foreground">{children}</p>;
}

export function Page({ href, children }: { href: string; children: ReactNode }) {
    return (
        <a
            href={href}
            target="_blank"
            rel="noreferrer"
            className="break-words text-link hover:underline"
        >
            {children}
        </a>
    );
}
