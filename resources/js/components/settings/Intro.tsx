import type { ReactNode } from 'react';

/** What a settings page is for, right under its title. */
export default function Intro({ children }: { children: ReactNode }) {
    return (
        <div className="mb-8 max-w-2xl space-y-2 text-body text-muted-foreground">{children}</div>
    );
}
